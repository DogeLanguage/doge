// Bundles the extension and vscode-languageclient into one file, so the
// packaged extension ships no node_modules.
import { build } from 'esbuild';

await build({
  entryPoints: ['src/extension.js'],
  bundle: true,
  outfile: 'dist/extension.js',
  platform: 'node',
  format: 'cjs',
  target: 'node18',
  external: ['vscode'],
  minify: true,
  logLevel: 'info',
});
