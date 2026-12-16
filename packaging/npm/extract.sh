#!/usr/bin/env bash
# Verify against the signed 0.1.4 release manifest pins before extracting any bytes.
set -euo pipefail
case "$(uname -m)" in
  aarch64) expected=7da04fa55698c331d2dd23e71b69a21117bfb1aa3d87d431035268da9ab63d27 ;;
  x86_64) expected=9cf7ac26e0c9b1ae638ead2a62da702fea11a04732c3709cbcdef6c2fea0ca61 ;;
  *) exit 2 ;;
esac
rpm=$(realpath "$1")
printf '%s  %s\n' "$expected" "$rpm" | sha256sum -c -
mkdir "$2"
cd "$2"
rpm2cpio "$rpm" | cpio -id ./usr/bin/rpichecksum
sha256sum usr/bin/rpichecksum
