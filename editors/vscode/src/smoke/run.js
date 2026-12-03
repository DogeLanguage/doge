'use strict';

// End-to-end smoke test: a pinned VS Code (downloaded by @vscode/test-electron)
// loads the bundled extension against the real `doge` binary, in a scratch
// workspace. Run it under a display (xvfb-run on Linux CI) after `npm run bundle`
// and a `cargo build -p dogelang`; DOGE_BINARY overrides the binary's path.

const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { runTests } = require('@vscode/test-electron');

const VSCODE_VERSION = '1.96.0';

async function main() {
  const extension = path.resolve(__dirname, '..', '..');
  const binary = path.resolve(
    process.env.DOGE_BINARY || path.join(extension, '..', '..', 'target', 'debug', 'doge')
  );
  if (!fs.existsSync(binary)) {
    throw new Error(`no doge binary at ${binary}: run cargo build -p dogelang first`);
  }
  const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'doge-smoke-'));
  fs.mkdirSync(path.join(workspace, '.vscode'));
  fs.writeFileSync(
    path.join(workspace, '.vscode', 'settings.json'),
    JSON.stringify({ 'doge.serverPath': binary })
  );
  fs.writeFileSync(
    path.join(workspace, 'main.doge'),
    '# Says hello.\nsuch greet much name:\n    return "hi " + name\nwow\nbark greet(nmae)\nwow\n'
  );
  try {
    await runTests({
      version: VSCODE_VERSION,
      extensionDevelopmentPath: extension,
      extensionTestsPath: path.join(__dirname, 'suite.js'),
      launchArgs: [workspace, '--disable-extensions', '--disable-workspace-trust'],
    });
  } finally {
    fs.rmSync(workspace, { recursive: true, force: true });
  }
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
