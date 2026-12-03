'use strict';

// The packaging facts vsce and the Marketplace rely on: a PNG icon of at least
// 128 px, the repository's license, a changelog, a README that names no stale
// version, and every contributed command and setting wired in the source.

const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const root = path.join(__dirname, '..', '..');
const read = (...parts) => fs.readFileSync(path.join(root, ...parts), 'utf8');
const manifest = JSON.parse(read('package.json'));

test('the icon is a PNG of at least 128 px', () => {
  const png = fs.readFileSync(path.join(root, manifest.icon));
  assert.equal(png.subarray(1, 4).toString(), 'PNG');
  assert.ok(png.readUInt32BE(16) >= 128 && png.readUInt32BE(20) >= 128);
});

test('the license is the repository license', () => {
  assert.equal(read('LICENSE'), read('..', '..', 'LICENSE'));
  assert.equal(manifest.license, 'Apache-2.0');
});

test('the changelog keeps an Unreleased section', () => {
  assert.match(read('CHANGELOG.md'), /^## \[Unreleased\]$/m);
});

test('the README names no version but the current one', () => {
  for (const [version] of read('README.md').matchAll(/\d+\.\d+\.\d+/g)) {
    assert.equal(version, manifest.version);
  }
});

test('every contributed command and setting is used by the extension', () => {
  const source = read('src', 'extension.js') + read('src', 'client.js');
  for (const { command } of manifest.contributes.commands) {
    assert.ok(source.includes(`'${command}'`), command);
  }
  assert.ok(source.includes("'serverPath'"));
  assert.ok(manifest.contributes.configuration.properties['doge.trace.server']);
  assert.deepEqual(
    manifest.capabilities.untrustedWorkspaces.restrictedConfigurations,
    ['doge.serverPath']
  );
});

test('the bundle is what ships: main points into dist, dependencies are bundled', () => {
  assert.equal(manifest.main, './dist/extension.js');
  assert.match(read('.vscodeignore'), /^!dist\/extension\.js$/m);
  for (const version of Object.values(manifest.devDependencies)) {
    assert.match(version, /^\d+\.\d+\.\d+$/, 'dev tools are pinned exactly');
  }
});
