import { readFileSync as read, writeFileSync as write } from 'node:fs';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import assert from 'node:assert/strict';

const snapshot = 'site/release.json';
const current = JSON.parse(read(snapshot));
const [mode, requested] = process.argv.slice(2);
const version = requested ?? current.version;
const valid = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/;
assert(valid.test(version) && version.split('.').every(n => Number(n) <= 65535), 'Expected major.minor.patch');
const series = version.split('.').slice(0, 2).join('.');
const tag = 'v' + version;
const title = 'SAMP Translator ' + series;
const repo = 'moreveal/samp-translator';
const url = 'https://github.com/' + repo + '/releases/download/' + tag + '/SAMPTranslator.zip';
const names = ['SAMPTranslator.asi', 'SAMPTranslator.zip'];
const text = path => read(path, 'utf8');
const sha = data => 'sha256:' + createHash('sha256').update(data).digest('hex');
const update = new Map();
function replace(file, pattern, replacement, count) {
  const original = text(file);
  const input = update.get(file) ?? original;
  assert.equal([...input.matchAll(pattern)].length, count, 'Review version markers in ' + file);
  const next = input.replace(pattern, replacement);
  if (next !== original) update.set(file, next);
}
function sources() {
  replace('crates/asi/Cargo.toml', /^(version\s*=\s*")\d+\.\d+\.\d+"/gm, '$1' + version + '"', 1);
  replace('Cargo.lock', /(name = "samp-asi"\r?\nversion = ")\d+\.\d+\.\d+"/g, '$1' + version + '"', 1);
  replace('crates/asi/native/menu/ui.cpp', /(constexpr char version\[\] = ")\d+\.\d+"/g, '$1' + series + '"', 1);
  replace('crates/asi/src/lib.rs', /SAMP Translator \d+\.\d+(?= +·)/g, title, 1);
  const guides = ['docs/BUILD.md', 'docs/ONLINE.md', 'docs/USAGE.md', 'docs/UNICODE.md', 'site/README.md'];
  for (const file of guides) replace(file, /SAMP Translator \d+\.\d+/g, title, 1);
  const announcement = 'docs/ANNOUNCEMENT.zh-CN.md';
  replace(announcement, /SAMP Translator \d+\.\d+/g, title, 2);
  replace(announcement, /\d+\.\d+(?= 版)/g, series, 1);
  for (const suffix of ['', '.ru', '.zh-CN']) {
    const file = 'README' + suffix + '.md';
    replace(file, /SAMP Translator \d+\.\d+/g, title, 1);
    replace(file, /(?<=%20)\d+\.\d+(?=-7448D8)/g, series, 1);
    replace(file, /(?<=alt="(?:Download|Скачать|下载) )\d+\.\d+(?=")/g, series, 1);
    replace(file, /https:\/\/github\.com\/moreveal\/samp-translator\/releases\/download\/v\d+\.\d+\.\d+\/SAMPTranslator\.zip/g, url, 2);
    replace('INSTALL' + suffix + '.md', /SAMP Translator \d+\.\d+/g, title, 1);
  }
  for (const file of ['INSTALL.ru.md', 'INSTALL.zh-CN.md', announcement]) {
    replace(file, /(?<=samp-translator\/releases\/tag\/)v\d+\.\d+\.\d+/g, tag, 1);
    if (file !== announcement) replace(file, /\d+\.\d+(?=[^\]\n]*\]\(https:\/\/github\.com\/moreveal\/samp-translator\/releases\/tag\/)/g, series, 1);
  }
}
function newer(old) {
  assert(valid.test(old));
  const parts = old.split('.').map(Number);
  const delta = version.split('.').map((n, i) => Number(n) - parts[i]).find(n => n !== 0);
  assert(delta > 0, 'Release version must increase from ' + old);
}
function localAssets() {
  return Object.fromEntries(names.map(name => [name, sha(read('dist/' + name))]));
}
function checkAssets(release) {
  assert.equal(release.tag_name, tag);
  assert.equal(release.name, title);
  assert.equal(release.prerelease, false);
  assert.equal(release.assets.length, 2);
  for (const name of names) {
    const asset = release.assets.find(a => a.name === name);
    assert(asset && asset.state === 'uploaded' && asset.size > 0, 'Missing ' + name);
    assert.match(asset.digest, /^sha256:[a-f0-9]{64}$/);
    assert.equal(asset.digest, current.digests[name], 'Unexpected digest for ' + name);
    if (name.endsWith('.zip')) {
      assert.equal(asset.size, current.zipBytes);
      if (!release.draft) assert.equal(asset.browser_download_url, url);
    }
  }
}
function api(path, ...args) {
  return JSON.parse(execFileSync('gh', ['api', 'repos/' + repo + '/' + path, ...args], {encoding:'utf8'}));
}
sources();
if (mode === 'prepare') {
  newer(current.version);
  for (const [file, value] of update) write(file, value);
} else {
  assert.equal(update.size, 0, 'Mismatched sources: ' + [...update.keys()].join(', '));
  if (mode === 'record') {
    newer(current.version);
    const metadata = {version, dateModified:new Date().toISOString().slice(0,10), downloadUrl:url,
      zipBytes:read('dist/' + names[1]).length, digests:localAssets()};
    write(snapshot, JSON.stringify(metadata, null, 2) + '\n');
  } else {
    assert.equal(current.version, version);
    assert.equal(current.downloadUrl, url);
    if (mode === 'check') {
      assert.deepEqual(current.digests, localAssets());
      assert.equal(current.zipBytes, read('dist/' + names[1]).length);
    } else if (mode === 'draft') {
      const draft = api('releases?per_page=100').find(r => r.tag_name === tag);
      assert(draft?.draft, 'Expected a draft');
      checkAssets(draft);
      newer(api('releases/latest').tag_name.slice(1));
    } else if (mode === 'publish') {
      assert.equal(process.env.GITHUB_REPOSITORY, repo);
      assert.equal(process.env.GITHUB_REF, 'refs/heads/main');
      const commit = process.env.GITHUB_SHA;
      assert.match(commit, /^[0-9a-f]{40}$/);
      assert.equal(api('commits/main').sha, commit, 'A newer commit is on main');
      assert.equal(api('commits/' + commit).commit.message.split('\n')[0], 'chore(release): ' + tag);
      const release = api('releases?per_page=100').find(r => r.tag_name === tag);
      assert(release, 'Expected a staged draft. Run release.ps1 first.');
      checkAssets(release);
      if (release.draft) {
        const latest = api('releases/latest');
        newer(latest.tag_name.slice(1));
        assert.equal(api('git/matching-refs/tags/' + tag).some(r => r.ref === 'refs/tags/' + tag), false, 'Tag already exists');
        const result = api('releases/' + release.id, '-X', 'PATCH', '-f', 'target_commitish=' + commit,
          '-F', 'draft=false', '-f', 'make_latest=true');
        checkAssets(result);
      }
      assert.equal(api('git/ref/tags/' + tag).object.sha, commit);
      checkAssets(api('releases/latest'));
    } else if (mode === 'pages') {
      const latest = api('releases/latest');
      checkAssets(latest);
      current.dateModified = latest.assets.find(a => a.name === names[1]).updated_at.slice(0,10);
      write(snapshot, JSON.stringify(current, null, 2) + '\n');
    } else throw Error('Expected prepare, record, check, publish or pages');
  }
}
console.log(mode, tag, title);
