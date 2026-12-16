'use strict';
// A loopback-only read-only npm registry. Install by name so npm selects the optional package.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const http = require('node:http');
const os = require('node:os');
const path = require('node:path');
const { createHash } = require('node:crypto');
const { execFile, execFileSync, spawnSync } = require('node:child_process');
const execute = require('node:util').promisify(execFile);
const digest = (data, hash = 'sha256', encoding = 'hex') =>
  createHash(hash).update(data).digest(encoding);
const read = file => fs.readFileSync(file, 'utf8');
const packs = path.resolve(process.argv[2]);
const registry = new Map();
const archives = [];
const handler = http.createServer((req, res) => {
  const entry = registry.get(decodeURIComponent(req.url.slice(1)));
  if (!entry || req.method !== 'GET') return res.writeHead(404).end();
  res.setHeader('content-type', Buffer.isBuffer(entry) ? 'application/octet-stream' : 'application/json');
  res.end(Buffer.isBuffer(entry) ? entry : JSON.stringify(entry));
});

function stage(url) {
  let launcher;
  for (const file of fs.readdirSync(packs).filter(f => f.endsWith('.tgz'))) {
    const tar = path.join(packs, file);
    const data = fs.readFileSync(tar);
    const pkg = JSON.parse(execFileSync('tar', ['-xOzf', tar, 'package/package.json']));
    const entries = execFileSync('tar', ['-tzf', tar], {encoding:'utf8'}).trim().split('\n');
    assert.deepEqual(entries.sort(), ['package.json', ...pkg.files].map(f => 'package/' + f).sort());
    assert(!pkg.scripts);
    assert(!registry.has(pkg.name));
    if (pkg.bin) {
      assert(!launcher);
      launcher = pkg;
    }
    const dist = {tarball: url + file, integrity: 'sha512-' + digest(data, 'sha512', 'base64')};
    registry.set(file, data);
    registry.set(pkg.name, {name: pkg.name, 'dist-tags': {latest: pkg.version},
      versions: {[pkg.version]: {...pkg, dist}}});
    archives.push(tar);
    console.log('tarball', digest(data), file);
  }
  assert(launcher);
  for (const arch of ['x64', 'arm64']) {
    assert.equal(launcher.optionalDependencies[launcher.name + '-linux-' + arch + '-gnu'], launcher.version);
  }
  return launcher;
}

async function install(cwd, url, pkg, include) {
  fs.mkdirSync(cwd);
  fs.writeFileSync(path.join(cwd, 'package.json'), '{"private":true}');
  await execute('npm', ['install', '--registry', url, '--ignore-scripts', '--no-audit', '--no-fund',
    '--fetch-retries=0', '--cache', path.join(cwd, 'cache'),
    include ? '--include=optional' : '--omit=optional', pkg.name + '@' + pkg.version],
    {cwd, timeout: 90000});
}

async function main() {
  assert.notEqual(process.getuid(), 0, 'use a non-root test user');
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'installed-'));
  try {
    await new Promise(resolve => handler.listen(0, '127.0.0.1', resolve));
    const url = 'http://127.0.0.1:' + handler.address().port + '/';
    const pkg = stage(url);
    const target = pkg.name + '-linux-' + process.arch + '-gnu';
    const other = pkg.name + '-linux-' + (process.arch === 'arm64' ? 'x64' : 'arm64') + '-gnu';
    const cwd = path.join(root, 'consumer');
    const missing = path.join(root, 'missing');
    await install(cwd, url, pkg, true);
    await install(missing, url, pkg, false);
    const modules = path.join(cwd, 'node_modules');
    assert(!fs.existsSync(path.join(modules, other)));
    assert(!fs.existsSync(path.join(missing, 'node_modules', target)));
    const bin = name => path.join(modules, '.bin', name);
    for (const name of Object.keys(pkg.bin)) {
      for (const dir of process.env.PATH.split(':')) assert(!fs.existsSync(path.join(dir, name)));
      const native = path.join(modules, target, 'bin', name);
      const hash = digest(fs.readFileSync(native));
      assert.equal(hash, read(path.join(packs, process.arch + '-' + name + '.sha256')).split(' ')[0]);
      const run = (exe, args) => spawnSync(exe, args, {cwd, encoding:'utf8', timeout:12000});
      const version = execFileSync(bin(name), ['--version'], {cwd, encoding:'utf8'});
      assert(version.includes(pkg.version));
      console.log('installed', hash, version.split('\n')[0]);
      const bad = ['--invalid argument; echo SHELL'];
      const expected = run(native, bad);
      const actual = run(bin(name), bad);
      assert(expected.status > 0);
      assert.equal(actual.status, expected.status);
      assert.equal(actual.stderr, expected.stderr);
      const omitted = run(path.join(missing, 'node_modules/.bin', name), ['--version']);
      assert.equal(omitted.status, 1);
      assert.match(omitted.stderr, /missing or unusable optional package/);
      const unsupported = run(process.execPath, ['-e',
        "Object.defineProperty(process,'platform',{value:'darwin'}); require(process.argv[1])", bin(name)]);
      assert.equal(unsupported.status, 1);
      assert.match(unsupported.stderr, /unsupported platform/);
      console.log(name, 'invalid exit', actual.status, 'omitted and unsupported PASS');
    }
    await require('./acceptance.cjs')({bin, root, cwd, archives});
  } finally {
    handler.close();
    fs.rmSync(root, {force:true, recursive:true});
  }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
