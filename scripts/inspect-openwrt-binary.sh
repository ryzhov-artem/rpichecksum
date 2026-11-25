#!/usr/bin/env bash
set -euo pipefail

usage() {
    echo "usage: scripts/inspect-openwrt-binary.sh BINARY" >&2
}

[[ "$#" -eq 1 ]] || { usage; exit 2; }
binary="$1"
[[ -f "$binary" ]] || { echo "binary not found: $binary" >&2; exit 1; }

for tool in file readelf objdump sha256sum stat; do
    command -v "$tool" >/dev/null || {
        echo "required inspection tool missing: $tool" >&2
        exit 1
    }
done

fail() {
    echo "FAIL: $*" >&2
    exit 1
}

file_output="$(file "$binary")"
elf_header="$(readelf -h "$binary")"
program_headers="$(readelf -l "$binary")"
dynamic_section="$(readelf -d "$binary" 2>&1 || true)"

echo "$file_output"
grep -Eq 'Class:[[:space:]]+ELF64' <<<"$elf_header" || fail "not ELF64"
grep -Eq "Data:[[:space:]]+2's complement, little endian" <<<"$elf_header" || fail "not little-endian"
grep -Eq 'Machine:[[:space:]]+AArch64' <<<"$elf_header" || fail "not AArch64"

if grep -q 'Requesting program interpreter' <<<"$program_headers"; then
    grep 'Requesting program interpreter' <<<"$program_headers" >&2
    fail "static artifact has an ELF interpreter"
fi
if grep -q '(NEEDED)' <<<"$dynamic_section"; then
    grep '(NEEDED)' <<<"$dynamic_section" >&2
    fail "static artifact requires shared libraries"
fi
dynamic_symbols="$(readelf --dyn-syms --wide "$binary" 2>/dev/null || true)"
if grep -Eq 'GLIBC|GLIBCXX|CXXABI' <<<"$dynamic_symbols"; then
    fail "glibc or C++ runtime symbol versions found"
fi

disassembly="$(mktemp "${TMPDIR:-/tmp}/rpichecksum-objdump.XXXXXX")"
trap 'rm -f -- "$disassembly"' EXIT
objdump -d "$binary" > "$disassembly"
for instruction in crc32cb crc32ch crc32cw crc32cx; do
    grep -Eiq "[[:space:]]${instruction}[[:space:]]" "$disassembly" || {
        fail "required CRC32C instruction missing: ${instruction}"
    }
done
if grep -Eiq '[[:space:]]pmull2?[[:space:]]' "$disassembly"; then
    fail "PMULL instruction found in AArch64 OpenWrt artifact"
fi

echo "ELF class: ELF64"
echo "machine: AArch64"
echo "endianness: little"
echo "interpreter: none"
echo "shared libraries: none"
echo "glibc symbol versions: none"
echo "CRC32C instructions: crc32cb crc32ch crc32cw crc32cx"
echo "PMULL instructions: none"
echo "bytes: $(stat -c %s "$binary")"
echo "sha256: $(sha256sum "$binary" | awk '{print $1}')"
