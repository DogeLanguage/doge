'use strict';

// Thin glue: launches the Doge language server (`doge lsp`) and connects it to
// VS Code. All language intelligence lives in the Rust server; this file finds
// the binary, explains how to install it when it is missing, and starts, stops,
// and restarts the client.

const vscode = require('vscode');
const { LanguageClient, TransportKind } = require('vscode-languageclient/node');
const { serverCommand, resolveCommand, DOCUMENT_SELECTOR } = require('./server-path');

const INSTALL_URL = 'https://github.com/DogeLanguage/doge#installation';

let client;

async function missingBinary(command) {
  const install = 'How to install';
  const settings = 'Open settings';
  const choice = await vscode.window.showErrorMessage(
    `Doge: could not find the doge binary (\`${command}\`), so diagnostics, completion, and ` +
      'navigation are off. Install Doge, or set doge.serverPath to the doge executable.',
    install,
    settings
  );
  if (choice === install) {
    vscode.env.openExternal(vscode.Uri.parse(INSTALL_URL));
  } else if (choice === settings) {
    vscode.commands.executeCommand('workbench.action.openSettings', 'doge.serverPath');
  }
}

async function start() {
  if (client) return;
  const command = serverCommand(vscode.workspace.getConfiguration('doge').get('serverPath'));
  const executable = resolveCommand(command);
  if (!executable) {
    await missingBinary(command);
    return;
  }
  const invocation = { command: executable, args: ['lsp'], transport: TransportKind.stdio };
  const serverOptions = { run: invocation, debug: invocation };
  const clientOptions = { documentSelector: DOCUMENT_SELECTOR };
  client = new LanguageClient('doge', 'Doge Language Server', serverOptions, clientOptions);
  try {
    await client.start();
  } catch (error) {
    client = undefined;
    vscode.window.showErrorMessage(`Doge: the language server did not start: ${error.message}`);
  }
}

async function stop() {
  if (!client) return;
  const running = client;
  client = undefined;
  await running.stop();
}

async function restart() {
  await stop();
  await start();
}

module.exports = { start, stop, restart };
