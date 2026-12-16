'use strict';
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { execFileSync, spawn } = require('node:child_process');
const { once } = require('node:events');

module.exports = async ({bin, cwd}) => {
  const cli = bin('rpichecksum');
  const run = (mode, ...args) => execFileSync(cli, args, {
    cwd, encoding:'utf8', input:Buffer.from('123456789'), timeout:10000,
    env:{...process.env, RPICHECKSUM_BACKEND:mode}
  }).trim();
  const backend = mode => {
    const raw = run(mode, 'info');
    console.log(mode, raw);
    const matches = [...raw.matchAll(/^crc32c_backend:\s*(\S+)[ \t]*$/gm)];
    return matches.length === 1 ? matches[0][1].toLowerCase() : undefined;
  };
  const auto = backend('auto');
  const scalar = backend('scalar');
  for (const mode of ['auto','scalar']) {
    const output = run(mode, 'crc32c', '-');
    assert.match(output, /^e3069283\s+-$/);
    console.log('compatibility PASS', mode, output);
  }
  assert.equal(scalar, 'scalar');
  const arm = process.arch === 'arm64';
  const expected = arm ? 'aarch64-crc' : 'x86-sse42';
  const flag = arm ? 'crc32' : 'sse4_2';
  const cpu = readFileSync('/proc/cpuinfo','utf8');
  const advertised = cpu.split('\n').some(line => /^(Features|flags)\s*:/.test(line) &&
    line.split(/\s+/).includes(flag));
  console.log('CPU', flag, advertised, 'hardware', !auto ? 'NOT VERIFIED' :
    !advertised ? 'NOT RUN' : auto === expected ? 'PASS' : 'FAIL');
  if (advertised) assert.equal(auto, expected);
  const child = spawn(cli, ['crc32c','-'], {cwd, stdio:['pipe','ignore','inherit']});
  const exit = once(child, 'exit');
  try {
    for (let i=0; i<100; i++) {
      if (require('node:fs').readlinkSync('/proc/' + child.pid + '/exe').endsWith('/rpichecksum')) break;
      await new Promise(r => setTimeout(r, 30));
    }
    assert(require('node:fs').readlinkSync('/proc/' + child.pid + '/exe').endsWith('/rpichecksum'));
    child.kill('SIGTERM');
    assert.deepEqual(await exit, [null,'SIGTERM']);
    console.log('signal PASS');
  } finally { child.kill('SIGKILL'); }
};
