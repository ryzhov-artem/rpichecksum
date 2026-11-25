#!/usr/bin/env bash
set -euo pipefail

usage() {
    echo "usage: scripts/test-release-cli.sh RELEASE_BINARY" >&2
    echo "requires Bash, standard utilities including truncate and readlink -f, and AArch64 CRC32 hardware" >&2
}

[[ "$#" -eq 1 ]] || { usage; exit 2; }
binary="$(readlink -f "$1")"
[[ -x "$binary" ]] || { echo "release binary is not executable: $binary" >&2; exit 1; }

tmp="$(mktemp -d "${TMPDIR:-/tmp}/rpichecksum-release-test.XXXXXX")"
cleanup() { chmod -R u+rwX "$tmp" 2>/dev/null || true; rm -rf -- "$tmp"; }
trap cleanup EXIT

expect_line() {
    local expected="$1"
    local actual="$2"
    [[ "$actual" == "$expected" ]] || {
        printf 'expected: %s\nactual:   %s\n' "$expected" "$actual" >&2
        exit 1
    }
}

export RPICHECKSUM_BACKEND=auto
auto_info="$("$binary" info)"
echo "$auto_info" | grep -Fq 'crc32c_backend: Aarch64Crc'
echo "$auto_info" | grep -Fq 'aarch64_crc_compiled: yes'
echo "$auto_info" | grep -Fq 'aarch64_crc_runtime: yes'

scalar_info="$(RPICHECKSUM_BACKEND=scalar "$binary" info)"
echo "$scalar_info" | grep -Fq 'crc32c_backend: Scalar'
hardware_info="$(RPICHECKSUM_BACKEND=aarch64-crc "$binary" info)"
echo "$hardware_info" | grep -Fq 'crc32c_backend: Aarch64Crc'

if RPICHECKSUM_BACKEND=aarch64-pmull "$binary" info >"$tmp/invalid.out" 2>"$tmp/invalid.err"; then
    echo "unsupported backend unexpectedly succeeded" >&2
    exit 1
fi
grep -Fq 'unsupported RPICHECKSUM_BACKEND' "$tmp/invalid.err"

expect_line '00000000  -' "$(printf '' | "$binary" crc32c -)"
expect_line 'e3069283  -' "$(printf '123456789' | "$binary" crc32c -)"

for size in 1 2 3 4 7 8 9 15 16 17 1048575 1048576 1048577 2097169; do
    fixture="$tmp/zeros-${size}.bin"
    truncate -s "$size" "$fixture"
    scalar="$(RPICHECKSUM_BACKEND=scalar "$binary" crc32c "$fixture")"
    hardware="$(RPICHECKSUM_BACKEND=aarch64-crc "$binary" crc32c "$fixture")"
    expect_line "$scalar" "$hardware"
    scalar_stdin="$(RPICHECKSUM_BACKEND=scalar "$binary" crc32c - < "$fixture")"
    hardware_stdin="$(RPICHECKSUM_BACKEND=aarch64-crc "$binary" crc32c - < "$fixture")"
    expect_line "$scalar_stdin" "$hardware_stdin"
done

data="$tmp/data"
mkdir -p "$data/subdir"
printf '123456789' > "$data/vector.txt"
truncate -s 1048577 "$data/subdir/boundary.bin"
manifest="$tmp/manifest.jsonl"
"$binary" manifest create "$data" --output "$manifest"
"$binary" manifest verify "$manifest" > "$tmp/verify-ok.out"
grep -Fq 'summary: ok=2 failed=0 missing=0 total=2' "$tmp/verify-ok.out"

# Additional files are intentionally outside v1 verification semantics.
printf 'additional' > "$data/additional.txt"
"$binary" manifest verify "$manifest" > "$tmp/verify-extra.out"
grep -Fq 'summary: ok=2 failed=0 missing=0 total=2' "$tmp/verify-extra.out"

printf 'changed!!' > "$data/vector.txt"
if "$binary" manifest verify "$manifest" > "$tmp/verify-changed.out"; then
    echo "changed manifest input unexpectedly verified" >&2
    exit 1
fi
grep -Fq 'FAILED  vector.txt' "$tmp/verify-changed.out"

printf '123456789' > "$data/vector.txt"
rm "$data/subdir/boundary.bin"
if "$binary" manifest verify "$manifest" > "$tmp/verify-missing.out"; then
    echo "missing manifest input unexpectedly verified" >&2
    exit 1
fi
grep -Fq 'MISSING subdir/boundary.bin' "$tmp/verify-missing.out"

if (( EUID == 0 )); then
    echo "skipped unreadable-input check (running as root)"
else
    printf 'unreadable' > "$tmp/unreadable.bin"
    chmod 000 "$tmp/unreadable.bin"
    if "$binary" crc32c "$tmp/unreadable.bin" > "$tmp/unreadable.out" 2> "$tmp/unreadable.err"; then
        echo "unreadable input unexpectedly succeeded" >&2
        exit 1
    fi
    grep -Eq 'Permission denied|could not read' "$tmp/unreadable.err"
fi

if "$binary" crc32c "$tmp/does-not-exist" > "$tmp/missing.out" 2> "$tmp/missing.err"; then
    echo "missing input unexpectedly succeeded" >&2
    exit 1
fi
grep -Fq 'No such file or directory' "$tmp/missing.err"

echo "release CLI tests: passed"
