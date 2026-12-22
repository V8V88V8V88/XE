const vscode = require("vscode");
const { execFile } = require("child_process");
const { LanguageClient } = require("vscode-languageclient/node");

let client;
let generation = 0;
let queue = Promise.resolve();

function xePath() {
  return (vscode.workspace.getConfiguration("xe").get("path") || "").trim() || "xe";
}

function hasLanguageServer(command) {
  return new Promise((resolve) => {
    execFile(command, ["help"], { timeout: 5000 }, (error, stdout, stderr) => {
      if (error && error.code === "ENOENT") {
        resolve("missing");
        return;
      }
      resolve(`${stdout}${stderr}`.includes("xe lsp") ? "ok" : "old");
    });
  });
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

function testCommand(platform, command, file) {
  if (platform === "win32") {
    const quote = (text) => `'${text.replace(/['\u2018-\u201b]/g, "$&$&")}'`;
    return `& ${quote(command)} test ${quote(file)}`;
  }
  const quote = (text) => `'${text.replace(/'/g, "'\\''")}'`;
  return `${quote(command)} test ${quote(file)}`;
}

function runTests(file) {
  const editor = vscode.window.activeTextEditor;
  file = typeof file === "string" ? file : editor && editor.document.languageId === "xe" && editor.document.uri.fsPath;
  if (!file) {
    vscode.window.showInformationMessage("XE: open an .xe file to run its tests.");
    return;
  }
  const terminal =
    vscode.window.terminals.find((t) => t.name === "XE tests") ||
    vscode.window.createTerminal({
      name: "XE tests",
      shellPath: process.platform === "win32" ? "powershell.exe" : undefined,
    });
  terminal.show(true);
  terminal.sendText(testCommand(process.platform, xePath(), file));
}

function activate(context) {
  context.subscriptions.push(
    vscode.commands.registerCommand("xe.restartLanguageServer", () => restart(context)),
    vscode.commands.registerCommand("xe.runTests", (file) => runTests(file)),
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
