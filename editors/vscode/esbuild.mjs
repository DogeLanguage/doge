// Bundles the extension and vscode-languageclient into one file, so the
// packaged extension ships no node_modules, and writes the bundled packages'
// licenses next to it.
import { writeFileSync } from 'node:fs';
import { build } from 'esbuild';
import bundle from './src/bundle.js';

const { metafile } = await build(bundle.options);
const dirs = bundle.bundledPackageDirs(metafile);
writeFileSync(bundle.NOTICES_FILE, bundle.thirdPartyNotices(dirs, process.cwd()));
console.log(`${bundle.NOTICES_FILE}: ${dirs.length} packages`);
