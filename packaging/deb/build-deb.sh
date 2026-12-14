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
for tool in dpkg-shlibdeps dpkg-gencontrol; do
    command -v "$tool" >/dev/null || {
        echo "$tool is required (install dpkg-dev)" >&2
        exit 1
    }
done

target_dir="${repo_root}/target"
dist_dir="${repo_root}/dist"
work_dir="$(mktemp -d "${TMPDIR:-/tmp}/${package}-deb.XXXXXX")"
pkg_root="${work_dir}/package"

cleanup() {
    rm -rf -- "$work_dir"
}
trap cleanup EXIT

cargo build --locked --release --target-dir "$target_dir" -p rpichecksum-cli
package_id="$(cargo pkgid --locked -p rpichecksum-cli)"
version="${package_id##*#}"
version="${version##*@}"
deb_file="${dist_dir}/${package}_${version}_${deb_arch}.deb"

binary="$target_dir/release/rpichecksum"
elf_header="$(LC_ALL=C readelf -h -- "$binary")"
if ! grep -Eq 'Machine:[[:space:]]+AArch64$' <<<"$elf_header"; then
    echo "refusing to package a non-AArch64 binary as arm64: $binary" >&2
    exit 1
fi

mkdir -p "$pkg_root/DEBIAN" "$pkg_root/usr/bin" "$pkg_root/usr/share/doc/${package}" \
    "$work_dir/debian" "$dist_dir"

install -m 0755 "$binary" "$pkg_root/usr/bin/rpichecksum"
install -m 0644 "$repo_root/README.md" "$pkg_root/usr/share/doc/${package}/README.md"
install -m 0644 "$repo_root/docs/validation/raspberry-pi-5.md" \
    "$pkg_root/usr/share/doc/${package}/raspberry-pi-5-validation.md"
install -m 0644 "$script_dir/copyright" "$pkg_root/usr/share/doc/${package}/copyright"
gzip -n -9 -c "$script_dir/changelog.Debian" \
    > "$pkg_root/usr/share/doc/${package}/changelog.Debian.gz"
chmod 0644 "$pkg_root/usr/share/doc/${package}/changelog.Debian.gz"
find "$pkg_root" -type d -exec chmod 0755 {} +

cp "$script_dir/control" "$work_dir/debian/control"
(
    cd "$work_dir"
    dpkg-shlibdeps -e"$pkg_root/usr/bin/rpichecksum"
    # Keep the local binary package version independent of the archive changelog.
    dpkg-gencontrol -p"$package" -P"$pkg_root" -l"$script_dir/changelog.Debian" -v"$version" -USource
)

dpkg-deb --root-owner-group --build "$pkg_root" "$deb_file"

echo "$deb_file"
