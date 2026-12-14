#!/usr/bin/env bash
set -euo pipefail

if [[ $# -gt 1 ]]; then
    echo "usage: $0 [SOURCE_ROOT]" >&2
    exit 2
fi

source_root=${1:-"$(dirname "${BASH_SOURCE[0]}")/.."}
cd "$source_root"

package_id=$(cargo pkgid --locked --offline -p rpichecksum-cli)
cargo_version=${package_id##*#}
cargo_version=${cargo_version##*@}
openwrt_version=$(sed -nE 's/^[[:space:]]*PKG_VERSION[[:space:]]*:=[[:space:]]*([^[:space:]]+)[[:space:]]*$/\1/p' \
    packaging/openwrt/Makefile)

if [[ $cargo_version != "$openwrt_version" ]]; then
    printf 'Release version mismatch: Cargo %s, OpenWrt PKG_VERSION %s\n' \
        "$cargo_version" "${openwrt_version:-<missing>}" >&2
    exit 1
fi
printf 'Release versions match: %s\n' "$cargo_version"
