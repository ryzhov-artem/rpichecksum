#!/usr/bin/env bash
set -euo pipefail

force=0
if [[ "${1:-}" == "--force" ]]; then
    force=1
    shift
fi

if [[ "$#" -ne 0 ]]; then
    echo "usage: packaging/deb/build-deb.sh [--force]" >&2
    exit 2
fi

package="rpichecksum"
deb_arch="arm64"
host_arch="$(dpkg --print-architecture)"
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "${script_dir}/../.." && pwd)"

if [[ "$host_arch" != "$deb_arch" && "$force" -ne 1 ]]; then
    echo "refusing to build ${deb_arch} package on host architecture ${host_arch}" >&2
    echo "pass --force to override" >&2
    exit 2
fi

cd "$repo_root"
version="$(cargo pkgid -p rpichecksum-cli | sed 's/.*#//')"
dist_dir="${repo_root}/dist"
pkg_root="$(mktemp -d "${TMPDIR:-/tmp}/${package}-deb.XXXXXX")"
deb_file="${dist_dir}/${package}_${version}_${deb_arch}.deb"

cleanup() {
    rm -rf "$pkg_root"
}
trap cleanup EXIT

cargo build --release -p rpichecksum-cli

mkdir -p "$pkg_root/DEBIAN"
mkdir -p "$pkg_root/usr/bin"
mkdir -p "$pkg_root/usr/share/doc/${package}"
mkdir -p "$dist_dir"
chmod 0755 "$pkg_root" "$pkg_root/DEBIAN"

install -m 0755 "$repo_root/target/release/rpichecksum" "$pkg_root/usr/bin/rpichecksum"
install -m 0644 "$repo_root/README.md" "$pkg_root/usr/share/doc/${package}/README.md"
install -m 0644 "$repo_root/docs/validation/raspberry-pi-5.md" \
    "$pkg_root/usr/share/doc/${package}/raspberry-pi-5-validation.md"
install -m 0644 "$script_dir/copyright" "$pkg_root/usr/share/doc/${package}/copyright"
gzip -n -9 -c "$script_dir/changelog.Debian" \
    > "$pkg_root/usr/share/doc/${package}/changelog.Debian.gz"
sed "s/@VERSION@/${version}/g" "$script_dir/control.template" > "$pkg_root/DEBIAN/control"
find "$pkg_root" -type d -exec chmod 0755 {} +

dpkg-deb --root-owner-group --build "$pkg_root" "$deb_file"

echo "$deb_file"
