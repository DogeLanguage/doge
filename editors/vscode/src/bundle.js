'use strict';

// The esbuild settings for the shipped bundle, and the license notices of the npm
// packages it inlines: MIT and ISC require their notice in every copy, and the
// minified bundle keeps none of it.

const fs = require('node:fs');
const path = require('node:path');

const NOTICES_FILE = 'dist/THIRD-PARTY-LICENSES';

const options = {
  entryPoints: ['src/extension.js'],
  bundle: true,
  outfile: 'dist/extension.js',
  platform: 'node',
  format: 'cjs',
  target: 'node18',
  external: ['vscode'],
  minify: true,
  metafile: true,
  logLevel: 'info',
};

const LICENSE_FILE = /^(licen[cs]e|copying|notice)(\.(md|txt))?$/i;

// The package folders (`node_modules/a`, `node_modules/@s/b`, nested ones too)
// that the bundle's input files come from, sorted.
function bundledPackageDirs(metafile) {
  const dirs = new Set();
  for (const input of Object.keys(metafile.inputs)) {
    const parts = input.split('/');
    const at = parts.lastIndexOf('node_modules');
    if (at < 0) continue;
    const length = parts[at + 1].startsWith('@') ? 3 : 2;
    dirs.add(parts.slice(0, at + length).join('/'));
  }
  return [...dirs].sort();
}

// One section per bundled package: its name, version, license, and every license
// or notice file it ships. Throws for a package that ships none.
function thirdPartyNotices(dirs, root) {
  const sections = dirs.map((dir) => {
    const full = path.join(root, dir);
    const manifest = JSON.parse(fs.readFileSync(path.join(full, 'package.json'), 'utf8'));
    const files = fs.readdirSync(full).filter((name) => LICENSE_FILE.test(name)).sort();
    if (files.length === 0) {
      throw new Error(`${manifest.name} ships no license file; add its notice by hand`);
    }
    const texts = files.map((name) => fs.readFileSync(path.join(full, name), 'utf8').trim());
    const rule = '='.repeat(72);
    return `${rule}\n${manifest.name} ${manifest.version} (${manifest.license})\n${rule}\n\n${texts.join('\n\n')}\n`;
  });
  return (
    'The Doge extension bundles these npm packages into dist/extension.js.\n' +
    'Their licenses follow.\n\n' +
    sections.join('\n')
  );
}

module.exports = { options, NOTICES_FILE, bundledPackageDirs, thirdPartyNotices };
