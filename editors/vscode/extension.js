const vscode = require("vscode");
const { execFile } = require("child_process");
const { LanguageClient } = require("vscode-languageclient/node");

let client;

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

async function start(context) {
  if (!vscode.workspace.getConfiguration("xe").get("languageServer.enabled", true)) {
    return;
  }
  const command = xePath();
  const status = await hasLanguageServer(command);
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

async function restart(context) {
  if (client) {
    await client.stop();
    client = undefined;
  }
  await start(context);
}

function activate(context) {
  context.subscriptions.push(
    vscode.commands.registerCommand("xe.restartLanguageServer", () => restart(context)),
    vscode.workspace.onDidChangeConfiguration((event) => {
      if (event.affectsConfiguration("xe")) {
        restart(context);
      }
    })
  );
  return start(context);
}

function deactivate() {
  return client ? client.stop() : undefined;
}

module.exports = { activate, deactivate };
