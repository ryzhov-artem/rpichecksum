'use strict';
const fs = require('node:fs');
const path = require('node:path');
const pkg = require('./package.json');

function fail(message) {
  console.error(pkg.name + ': ' + message);
  process.exit(1);
}

module.exports = function launch(command) {
  const { platform, arch } = process;
  if (platform !== 'linux' || !['x64', 'arm64'].includes(arch)) {
    fail('unsupported platform ' + platform + '/' + arch + ' (Linux x64 or arm64 required)');
  }
  const glibc = process.report.getReport().header.glibcVersionRuntime;
  const [major, minor] = (glibc || '').split('.').map(Number);
  if (!(major > 2 || (major === 2 && minor >= 34))) {
    fail('unsupported libc (GNU libc 2.34 or later required)');
  }
  if (typeof process.execve !== 'function') {
    fail('Node.js 22.15 on 22.x or Node.js 24+ required');
  }

  const name = pkg.name + '-linux-' + arch + '-gnu';
  let binary;
  try {
    const manifest = require.resolve(name + '/package.json');
    const target = JSON.parse(fs.readFileSync(manifest, 'utf8'));
    if (target.name !== name || target.version !== pkg.version) {
      fail('expected ' + name + '@' + pkg.version + ', found ' + target.name + '@' + target.version);
    }
    binary = path.join(path.dirname(manifest), 'bin', command);
    fs.accessSync(binary, fs.constants.X_OK);
  } catch (error) {
    fail('missing or unusable optional package ' + name + '@' + pkg.version +
      ' (' + error.code + '). Reinstall with npm install --include=optional');
  }

  // Replacing Node preserves the process ID, standard streams, exit status and signals.
  process.execve(binary, [binary, ...process.argv.slice(2)], { ...process.env });
};
