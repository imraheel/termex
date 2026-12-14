#!/usr/bin/env node
// Set the app version everywhere it's recorded: scripts/set-version.mjs 0.2.0
import { readFileSync, writeFileSync } from 'node:fs';

const version = process.argv[2];
if (!/^\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?$/.test(version ?? '')) {
  console.error('usage: scripts/set-version.mjs <major.minor.patch>');
  process.exit(1);
}

const edit = (path, fn) => {
  const before = readFileSync(path, 'utf8');
  const after = fn(before);
  if (after === before) throw new Error(`${path}: version not found`);
  writeFileSync(path, after);
  console.log(`${path} → ${version}`);
};

edit('src-tauri/tauri.conf.json', (s) => s.replace(/("version":\s*")[^"]+(")/, `$1${version}$2`));
edit('package.json', (s) => s.replace(/("version":\s*")[^"]+(")/, `$1${version}$2`));
// [workspace.package] version in the root Cargo.toml (crates inherit it).
edit('Cargo.toml', (s) => s.replace(/(\[workspace\.package\][^[]*?\nversion\s*=\s*")[^"]+(")/, `$1${version}$2`));
console.log('Now run: cargo update --workspace');
