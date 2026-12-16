#!/usr/bin/env bash
# pack.sh OUTPUT [arm64|x64 BIN_DIR]. With no target, pack only the launcher.
set -euo pipefail
[[ $# == 1 || $# == 3 ]] || exit 2
mkdir -p "$1"
out=$(realpath "$1")
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
arch=${2:-launcher}
case "$arch" in
  x64) machine='Advanced Micro Devices X86-64'; loader=/lib64/ld-linux-x86-64.so.2 ;;
  arm64) machine=AArch64; loader=/lib/ld-linux-aarch64.so.1 ;;
  launcher) [[ $# == 1 ]] ;;
  *) exit 2 ;;
esac
export LC_ALL=C
cp "$here/$arch/package.json" "$here/launcher/README.md" "$tmp/"
cp "$here/../../LICENSE-MIT" "$tmp/"
mkdir "$tmp/bin"
if [[ $arch == launcher ]]; then
  cp "$here/launcher/launch.cjs" "$tmp/"
  install -m755 "$here/launcher/bin/"*.cjs "$tmp/bin/"
else
  if [[ $arch == arm64 ]]; then
    digest=1a77eb1f47503fc6519392e57f8209622d1189ee94641b55e467bdf433207833
  else
    digest=20b1a36db6cfaeb658d466d088f787a26da488f0d8582d0573b414fb9d73e03b
  fi
  printf '%s  %s\n' "$digest" "$3/rpichecksum" | sha256sum -c -
  name=rpichecksum
  file="$tmp/bin/$name"
  install -m755 "$3/$name" "$file"
  report="$out/$arch-$name.elf"
  readelf -W -h -l -d -V "$file" > "$report"
  grep -F 'Machine:' "$report" | grep -F "$machine"
  grep -F "Requesting program interpreter: $loader]" "$report"
  grep NEEDED "$report"
  grep -oE 'GLIBC_[0-9.]+' "$report" | sort -Vu | tail -1 | grep -x GLIBC_2.34
  (cd "$tmp/bin" && sha256sum "$name") > "$out/$arch-$name.sha256"
fi
cd "$tmp"
npm pack --dry-run --ignore-scripts --json > "$out/$arch.dry.json"
npm pack --ignore-scripts --json --pack-destination "$out" > "$out/$arch.json"
node - "$out" "$arch" <<'NODE'
const assert = require('node:assert/strict');
const [out, arch] = process.argv.slice(2);
const allow = ['package.json', ...require('./package.json').files].sort();
for (const suffix of ['.dry.json', '.json']) {
  const [pack] = require(out + '/' + arch + suffix);
  assert.deepEqual(pack.files.map(f => f.path).sort(), allow);
  console.log(pack.name, pack.version, pack.filename, suffix);
}
NODE
