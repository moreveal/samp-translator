// Exercise version changes on isolated copies, including a major rollover.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, copyFileSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { spawnSync } from 'node:child_process';
const script = resolve('scripts/release.mjs');
mkdirSync('target', {recursive:true});
const cwd = mkdtempSync('target/release-test-');
for (const path of ['Cargo.lock', 'crates/asi/Cargo.toml', 'crates/asi/src/lib.rs',
  'crates/asi/native/menu/ui.cpp', 'site/README.md', 'site/release.json',
  'docs/BUILD.md', 'docs/ONLINE.md', 'docs/UNICODE.md', 'docs/USAGE.md', 'docs/ANNOUNCEMENT.zh-CN.md',
  ...['README', 'INSTALL'].flatMap(n => ['', '.ru', '.zh-CN'].map(l => n + l + '.md'))]) {
  const dst = join(cwd, path);
  mkdirSync(dirname(dst), {recursive:true});
  copyFileSync(path, dst);
}
const read = file => readFileSync(join(cwd, file), 'utf8');
const write = (file, value) => writeFileSync(join(cwd, file), value);
function run(mode, version, ok = true) {
  const child = spawnSync(process.execPath, [script, mode, version], {cwd, encoding:'utf8'});
  assert.equal(child.status === 0, ok, child.stderr || mode + ' ' + version);
}
const initial = JSON.parse(read('site/release.json')).version;
const [major, minor, patch] = initial.split('.').map(Number);
run('prepare', initial, false);
run('prepare', '0.0.1', false);
run('prepare', '7.8', false);
mkdirSync(join(cwd, 'dist'));
write('dist/SAMPTranslator.asi', 'test');
write('dist/SAMPTranslator.zip', 'zip');
for (const version of [[major,minor,patch+1],[major,minor+1,0],[major+1,0,0]]) {
  const full = version.join('.');
  const display = version.slice(0,2).join('.');
  run('prepare', full);
  run('record', full);
  run('check', full);
  assert(read('README.ru.md').includes('Скачать ' + display + '"'));
  assert(read('README.zh-CN.md').includes('/v' + full + '/SAMPTranslator.zip'));
  assert(read('crates/asi/native/menu/ui.cpp').includes('version[] = "' + display + '"'));
  assert(read('Cargo.lock').includes('version = "' + full + '"'));
}
write('dist/SAMPTranslator.asi', 'wrong');
run('check', [major+1,0,0].join('.'), false);
console.log('Version rollovers, stale builds and invalid inputs checked.');
