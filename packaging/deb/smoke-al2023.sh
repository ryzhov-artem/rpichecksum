#!/usr/bin/env bash
set -euo pipefail

binary=/rpichecksum
binary_sha=${1:-}
require_hardware=${2:-false}
if [[ ! $binary_sha =~ ^[0-9a-f]{64}$ ||
      ( $require_hardware != true && $require_hardware != false ) ]]; then
    echo "usage: bash -s -- BINARY_SHA256 [true|false] < smoke-al2023.sh" >&2
    exit 2
fi

. /etc/os-release
arch=$(uname -m)
printf 'container_os=%s %s\ncontainer_arch=%s\n' "$ID" "$VERSION_ID" "$arch"
getconf GNU_LIBC_VERSION
if [[ $ID != amzn || $VERSION_ID != 2023 || $arch != aarch64 ]]; then
    echo "Expected Amazon Linux 2023 on aarch64" >&2
    exit 1
fi
printf 'binary_sha256=%s\n' "$binary_sha"
printf '%s  %s\n' "$binary_sha" "$binary" | sha256sum --check

logs=$(mktemp -d)
trap 'rm -rf -- "$logs"' EXIT

info_rc=0
"$binary" info > "$logs/info.stdout" 2> "$logs/info.stderr" || info_rc=$?

crc_rc=0
printf '%s' 123456789 | "$binary" crc32c - > "$logs/crc32c.stdout" 2> "$logs/crc32c.stderr" || crc_rc=$?

printf 'info_rc=%s\ncrc32c_rc=%s\n' "$info_rc" "$crc_rc"
for command in info crc32c; do
    for stream in stdout stderr; do
        printf '%s.%s\n' "$command" "$stream"
        cat "$logs/$command.$stream"
    done
done

compatibility=FAIL
# Compare the exact output bytes, including the final newline.
expected_output=$(printf '%s\n' 'e3069283  -' | sha256sum)
if [[ $crc_rc == 0 && $(sha256sum < "$logs/crc32c.stdout") == "$expected_output" ]]; then
    compatibility=PASS
fi

hardware='NOT VERIFIED'
if [[ $info_rc == 0 ]]; then
    backend=$(sed -n 's/^crc32c_backend: //p' "$logs/info.stdout")
    case "$backend" in
        Aarch64Crc|aarch64-crc) hardware=PASS ;;
        Scalar|scalar) hardware=FAIL ;;
    esac
fi
printf 'compatibility=%s\nhardware=%s\n' "$compatibility" "$hardware"

[[ $compatibility == PASS && ( $require_hardware == false || $hardware == PASS ) ]]
