'use strict';

// Runs inside the VS Code under test: opens a file with a misspelt name and
// checks the extension's language, diagnostics, quick fix, hover, and restart
// command.

const assert = require('node:assert/strict');
const path = require('node:path');
const vscode = require('vscode');

const TIMEOUT_MS = 60000;

async function eventually(what, probe) {
  const deadline = Date.now() + TIMEOUT_MS;
  for (;;) {
    const value = await probe();
    if (value) return value;
    if (Date.now() > deadline) throw new Error(`timed out waiting for ${what}`);
    await new Promise((resolve) => setTimeout(resolve, 250));
  }
}

async function hoverText(uri, position) {
  const hovers = await vscode.commands.executeCommand('vscode.executeHoverProvider', uri, position);
  return (hovers || [])
    .flatMap((hover) => hover.contents)
    .map((content) => (typeof content === 'string' ? content : content.value))
    .join('\n');
}

async function run() {
  const folder = vscode.workspace.workspaceFolders[0].uri.fsPath;
  const uri = vscode.Uri.file(path.join(folder, 'main.doge'));
  const document = await vscode.workspace.openTextDocument(uri);
  await vscode.window.showTextDocument(document);
  assert.equal(document.languageId, 'doge');

  const diagnostics = await eventually('a diagnostic', () => {
    const found = vscode.languages.getDiagnostics(uri);
    return found.length > 0 && found;
  });
  assert.equal(diagnostics[0].code, 'E0301');
  assert.equal(diagnostics[0].range.start.line, 4);

  const actions = await vscode.commands.executeCommand(
    'vscode.executeCodeActionProvider',
    uri,
    diagnostics[0].range,
    vscode.CodeActionKind.QuickFix.value
  );
  const fix = (actions || []).find((action) => action.isPreferred);
  assert.ok(fix, 'a preferred quick fix');
  assert.equal(fix.title, 'Replace `gret` with `greet`');
  assert.ok(await vscode.workspace.applyEdit(fix.edit));
  assert.equal(document.lineAt(4).text, 'bark greet(greet)');

  const call = new vscode.Position(4, 6);
  const hover = await eventually('a hover', () => hoverText(uri, call));
  assert.match(hover, /such greet much name/);
  assert.match(hover, /Says hello\./);

  const commands = await vscode.commands.getCommands(true);
  assert.ok(commands.includes('doge.restartServer'));
  await vscode.commands.executeCommand('doge.restartServer');
  await eventually('a hover after a restart', () => hoverText(uri, call));
}

module.exports = { run };
