#!/usr/bin/env bash
set -euo pipefail

usage() {
    cat >&2 <<'USAGE'
usage: scripts/inspect-binary.sh BIN

Inspect a candidate OpenWrt/musl rpichecksum binary for architecture,
dynamic interpreter, dynamic dependencies, and glibc/C++ symbol versions.
USAGE
}

if [[ "${1:-}" == "-h" || "${1:-}" == "--help" ]]; then
    usage
    exit 0
fi

if [[ "$#" -ne 1 ]]; then
    usage
    exit 2
fi

bin="$1"
fail=0

if [[ ! -f "$bin" ]]; then
    echo "binary not found: ${bin}" >&2
    exit 1
fi

echo "binary: ${bin}"
file "$bin"
echo

readelf -h "$bin" | grep -E 'Class|Data|Machine|OS/ABI'
if ! readelf -h "$bin" | grep -q 'Machine:[[:space:]]*AArch64'; then
    echo "BAD: binary is not AArch64" >&2
    fail=1
fi
echo

interpreter="$(readelf -l "$bin" | grep 'Requesting program interpreter' || true)"
if [[ -z "$interpreter" ]]; then
    echo "no dynamic interpreter shown"
elif grep -q '/lib/ld-musl-aarch64.so.1' <<<"$interpreter"; then
    echo "$interpreter"
    echo "OK: musl dynamic interpreter"
else
    echo "$interpreter"
    echo "BAD: unexpected dynamic interpreter" >&2
    fail=1
fi
echo

needed="$(readelf -d "$bin" 2>/dev/null | grep NEEDED || true)"
if [[ -z "$needed" ]]; then
    echo "no dynamic NEEDED libraries shown"
else
    echo "$needed"
fi
echo

symbol_versions="$(readelf --dyn-syms --wide "$bin" 2>/dev/null \
    | grep -E 'GLIBC|GLIBCXX|CXXABI' || true)"
if [[ -n "$symbol_versions" ]]; then
    echo "$symbol_versions"
    echo "BAD: glibc/c++ symbols found" >&2
    fail=1
else
    echo "OK: no glibc/c++ symbol versions found"
fi

exit "$fail"
