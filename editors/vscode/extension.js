const vscode = require("vscode");
const { execFile } = require("child_process");
const { LanguageClient } = require("vscode-languageclient/node");

let client;
let generation = 0;
let queue = Promise.resolve();

function xePath() {
  return (vscode.workspace.getConfiguration("xe").get("path") || "").trim() || "xe";
}

function helpText(command) {
  return new Promise((resolve) => {
    execFile(command, ["help"], { timeout: 5000 }, (error, stdout, stderr) => {
      resolve(error && error.code === "ENOENT" ? undefined : `${stdout}${stderr}`);
    });
  });
}

async function hasLanguageServer(command) {
  const help = await helpText(command);
  if (help === undefined) {
    return "missing";
  }
  return help.includes("xe lsp") ? "ok" : "old";
}

async function start(context, current) {
  if (!vscode.workspace.getConfiguration("xe").get("languageServer.enabled", true)) {
    return;
  }
  const command = xePath();
  const status = await hasLanguageServer(command);
  if (current !== generation) {
    return;
  }
  if (status === "missing") {
    vscode.window.showWarningMessage(
      `XE: could not find '${command}'. Install XE, or set "xe.path" to the xe program, to get errors while you type.`
    );
    return;
  }
  if (status === "old") {
    const key = "xe.oldVersionWarned";
    if (!context.globalState.get(key)) {
      context.globalState.update(key, true);
      vscode.window.showInformationMessage(
        "XE: this version of xe has no language server. Run 'xe update' to get errors while you type."
      );
    }
    return;
  }
  client = new LanguageClient(
    "xe",
    "XE",
    { command, args: ["lsp"] },
    { documentSelector: [{ scheme: "file", language: "xe" }] }
  );
  await client.start();
}

async function stop() {
  const running = client;
  client = undefined;
  if (running) {
    await running.stop().catch(() => undefined);
  }
}

function restart(context) {
  const current = ++generation;
  queue = queue.then(async () => {
    await stop();
    if (current !== generation) {
      return;
    }
    try {
      await start(context, current);
    } catch (error) {
      client = undefined;
      vscode.window.showErrorMessage(`XE: the language server did not start. ${error.message || error}`);
    }
  });
  return queue;
}

function terminalCommand(platform, command, action, file) {
  if (platform === "win32") {
    const quote = (text) => `'${text.replace(/['\u2018-\u201b]/g, "$&$&")}'`;
    return `& ${quote(command)} ${action} ${quote(file)}`;
  }
  const quote = (text) => `'${text.replace(/'/g, "'\\''")}'`;
  return `${quote(command)} ${action} ${quote(file)}`;
}

function openFile(file) {
  if (file && file.fsPath) {
    return file.fsPath;
  }
  if (typeof file === "string") {
    return file;
  }
  const editor = vscode.window.activeTextEditor;
  return editor && editor.document.languageId === "xe" ? editor.document.uri.fsPath : undefined;
}

function runInTerminal(name, action, file) {
  const terminal =
    vscode.window.terminals.find((t) => t.name === name && t.exitStatus === undefined) ||
    vscode.window.createTerminal({
      name,
      shellPath: process.platform === "win32" ? "powershell.exe" : undefined,
    });
  terminal.show(true);
  terminal.sendText(terminalCommand(process.platform, xePath(), action, file));
}

async function saved(file) {
  const document = vscode.workspace.textDocuments.find((d) => d.uri.fsPath === file);
  return !document || !document.isDirty || document.save();
}

async function runFile(target) {
  const file = openFile(target);
  if (!file) {
    vscode.window.showInformationMessage("XE: open an .xe file to run it.");
    return;
  }
  if (await saved(file)) {
    runInTerminal("XE", "run", file);
  }
}

function debugFile(target) {
  const file = openFile(target);
  if (!file) {
    vscode.window.showInformationMessage("XE: open an .xe file to debug it.");
    return;
  }
  const folder = vscode.workspace.getWorkspaceFolder(vscode.Uri.file(file));
  return vscode.debug.startDebugging(folder, debugConfiguration(file));
}

function debugConfiguration(program) {
  return { type: "xe", request: "launch", name: "Debug XE file", program };
}

const debugConfigurations = {
  provideDebugConfigurations() {
    return [debugConfiguration("${file}")];
  },
  resolveDebugConfiguration(folder, config) {
    if (!config.type && !config.request && !config.name) {
      const file = openFile();
      if (!file) {
        vscode.window.showInformationMessage("XE: open an .xe file to debug it.");
        return undefined;
      }
      return debugConfiguration(file);
    }
    return config;
  },
  async resolveDebugConfigurationWithSubstitutedVariables(folder, config) {
    const command = xePath();
    const help = await helpText(command);
    if (help === undefined) {
      vscode.window.showErrorMessage(`XE: could not find '${command}'. Install XE, or set "xe.path" to the xe program.`);
      return undefined;
    }
    if (!help.includes("xe debug-adapter")) {
      vscode.window.showErrorMessage("XE: this version of xe has no debugger. Run 'xe update' to get it.");
      return undefined;
    }
    return config;
  },
};

const debugAdapter = {
  createDebugAdapterDescriptor() {
    return new vscode.DebugAdapterExecutable(xePath(), ["debug-adapter"]);
  },
};

function runTests(target) {
  const file = openFile(target);
  if (!file) {
    vscode.window.showInformationMessage("XE: open an .xe file to run its tests.");
    return;
  }
  runInTerminal("XE tests", "test", file);
}

function activate(context) {
  context.subscriptions.push(
    vscode.commands.registerCommand("xe.restartLanguageServer", () => restart(context)),
    vscode.commands.registerCommand("xe.runTests", (file) => runTests(file)),
    vscode.commands.registerCommand("xe.runFile", (file) => runFile(file)),
    vscode.commands.registerCommand("xe.debugFile", (file) => debugFile(file)),
    vscode.debug.registerDebugConfigurationProvider("xe", debugConfigurations),
    vscode.debug.registerDebugAdapterDescriptorFactory("xe", debugAdapter),
    vscode.workspace.onDidChangeConfiguration((event) => {
      if (event.affectsConfiguration("xe")) {
        restart(context);
      }
    })
  );
  return restart(context);
}

function deactivate() {
  generation += 1;
  queue = queue.then(stop);
  return queue;
}

module.exports = { activate, deactivate };
