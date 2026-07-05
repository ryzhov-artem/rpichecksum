#!/usr/bin/env bash
set -euo pipefail

mode="--extract-only"
if [[ "${1:-}" == "--extract-only" || "${1:-}" == "--system" ]]; then
    mode="$1"
    shift
fi

if [[ "$#" -ne 1 ]]; then
    echo "usage: packaging/deb/smoke-install.sh [--extract-only|--system] DIST_DEB" >&2
    exit 2
fi

deb_file="$1"
if [[ ! -f "$deb_file" ]]; then
    echo "package not found: $deb_file" >&2
    exit 2
fi

case "$mode" in
    --extract-only)
        tmp_dir="$(mktemp -d "${TMPDIR:-/tmp}/rpichecksum-deb-smoke.XXXXXX")"
        cleanup() {
            rm -rf "$tmp_dir"
        }
        trap cleanup EXIT

        dpkg-deb -I "$deb_file" >/dev/null
        dpkg-deb -c "$deb_file" >/dev/null
        dpkg-deb -x "$deb_file" "$tmp_dir/root"
        "$tmp_dir/root/usr/bin/rpichecksum" info >/dev/null
        checksum="$(printf 123456789 | "$tmp_dir/root/usr/bin/rpichecksum" crc32c -)"
        if [[ "$checksum" != "e3069283  -" ]]; then
            echo "unexpected checksum output: $checksum" >&2
            exit 1
        fi
        ;;
    --system)
        if [[ "${EUID:-$(id -u)}" -ne 0 ]]; then
            echo "--system mode must run as root because it uses apt install/remove" >&2
            exit 2
        fi

        deb_dir="$(cd "$(dirname "$deb_file")" && pwd)"
        deb_name="$(basename "$deb_file")"
        apt install -y "${deb_dir}/${deb_name}"
        rpichecksum info >/dev/null
        checksum="$(printf 123456789 | rpichecksum crc32c -)"
        if [[ "$checksum" != "e3069283  -" ]]; then
            echo "unexpected checksum output after install: $checksum" >&2
            exit 1
        fi
        apt remove -y rpichecksum
        ;;
    *)
        echo "unknown smoke mode: $mode" >&2
        exit 2
        ;;
esac
