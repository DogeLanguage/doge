'use strict';

// Finds the doge executable the way a shell would, so a missing one is reported
// with install instructions before the language client tries to spawn it, and names
// the documents it serves. Kept vscode-free so it is unit-testable.

const fs = require('node:fs');
const path = require('node:path');

// The command a `doge.serverPath` setting names: the setting, or `doge`.
function serverCommand(configured) {
  const trimmed = typeof configured === 'string' ? configured.trim() : '';
  return trimmed || 'doge';
}

function isFile(candidate) {
  try {
    return fs.statSync(candidate).isFile();
  } catch {
    return false;
  }
}

// The executable `command` runs: itself when it names a path, else the first
// match on PATH (trying PATHEXT's extensions on Windows), or null.
function resolveCommand(command, env = process.env, platform = process.platform) {
  const extensions =
    platform === 'win32' ? ['', ...(env.PATHEXT || '.EXE;.CMD;.BAT').split(';')] : [''];
  const withExtensions = (base) => extensions.map((ext) => base + ext);
  if (command.includes('/') || command.includes('\\')) {
    return withExtensions(command).find(isFile) || null;
  }
  const dirs = (env.PATH || env.Path || '').split(path.delimiter).filter(Boolean);
  for (const dir of dirs) {
    const found = withExtensions(path.join(dir, command)).find(isFile);
    if (found) return found;
  }
  return null;
}

// The documents the server checks: files on disk and unsaved buffers. Other schemes, such as
// the old revision in a git diff, are not the user's program.
const DOCUMENT_SELECTOR = [
  { scheme: 'file', language: 'doge' },
  { scheme: 'untitled', language: 'doge' },
];

module.exports = { serverCommand, resolveCommand, DOCUMENT_SELECTOR };
