'use strict';

// The vsix ships the license of every npm package the bundle inlines.

const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { build } = require('esbuild');

const bundle = require('../bundle');

const root = path.join(__dirname, '..', '..');

test('package folders come from node_modules paths, scoped and nested ones too', () => {
  const metafile = {
    inputs: {
      'src/extension.js': {},
      'node_modules/semver/index.js': {},
      'node_modules/semver/functions/parse.js': {},
      'node_modules/@scope/pkg/lib/a.js': {},
      'node_modules/a/node_modules/b/b.js': {},
    },
  };
  assert.deepEqual(bundle.bundledPackageDirs(metafile), [
    'node_modules/@scope/pkg',
    'node_modules/a/node_modules/b',
    'node_modules/semver',
  ]);
});

test('the notices cover every package the real bundle inlines, with its license text', async () => {
  const { metafile } = await build({
    ...bundle.options,
    absWorkingDir: root,
    write: false,
    logLevel: 'silent',
  });
  const dirs = bundle.bundledPackageDirs(metafile);
  assert.ok(dirs.includes('node_modules/vscode-languageclient'));
  const notices = bundle.thirdPartyNotices(dirs, root);
  for (const dir of dirs) {
    const { name, version } = JSON.parse(fs.readFileSync(path.join(root, dir, 'package.json')));
    assert.ok(notices.includes(`${name} ${version} (`), name);
  }
  assert.ok(notices.includes('Permission is hereby granted'));
});

test('the vsix ships the notices file', () => {
  const ignore = fs.readFileSync(path.join(root, '.vscodeignore'), 'utf8');
  assert.ok(ignore.split('\n').includes(`!${bundle.NOTICES_FILE}`));
});
