#!/usr/bin/env bash
set -euo pipefail

if [[ $# -lt 1 || $# -gt 2 ]]; then
    echo "usage: $0 OUTPUT_DIR [ARCHIVE_PUBLIC_KEYRING]" >&2
    exit 2
fi

archive=https://apt.ryzhov.website
fingerprint=6D8B3463113E6804658D97CB95CD40A611685FEE
index=main/binary-arm64/Packages
package=rpichecksum
version=0.1.4-1
architecture=arm64
deb_sha=70eefd53fcd33328448583be51673d3e75a688c541e301820f331d013097281c
output=$1
mkdir -p "$output"
output=$(cd "$output" && pwd)

download() {
    curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
        --retry 2 --connect-timeout 15 --max-time 120 --output "$2" "$1"
}

keyring=${2:-"$output/ryzhov-archive.gpg"}
if [[ $# == 1 ]]; then
    download "$archive/rdynamo.gpg" "$keyring"
else
    keyring=$(realpath "$keyring")
fi
download "$archive/dists/trixie/InRelease" "$output/InRelease"
# Write the verified cleartext instead of parsing the OpenPGP envelope.
gpgv --keyring "$keyring" --status-fd 1 --output "$output/Release" \
    "$output/InRelease" > "$output/gpgv.status"
if ! awk -v fingerprint="$fingerprint" '
    $1 == "[GNUPG:]" && $2 == "VALIDSIG" && ($3 == fingerprint || $12 == fingerprint) {
        valid = 1
    }
    END { exit !valid }
' "$output/gpgv.status"; then
    echo "InRelease signature did not match the archive fingerprint" >&2
    exit 1
fi
printf 'archive_fingerprint=%s\n' "$fingerprint"

index_sha=$(awk -v path="$index" '
    /^SHA256:$/ { section = 1; next }
    /^[^[:space:]]/ { section = 0 }
    section && $3 == path { print $1 }
' "$output/Release")
[[ $index_sha =~ ^[0-9a-f]{64}$ ]]
download "$archive/dists/trixie/$index" "$output/Packages"
printf 'Packages_sha256=%s\n' "$index_sha"
printf '%s  %s\n' "$index_sha" "$output/Packages" | sha256sum --check

stanza=$(awk -v package="$package" -v version="$version" -v arch="$architecture" '
    BEGIN { RS = ""; FS = "\n" }
    {
        name = release = cpu = ""
        for (i = 1; i <= NF; i++) {
            if ($i ~ /^Package: /) name = substr($i, 10)
            if ($i ~ /^Version: /) release = substr($i, 10)
            if ($i ~ /^Architecture: /) cpu = substr($i, 15)
        }
        if (name == package && release == version && cpu == arch) {
            print
            matches++
        }
    }
    END { exit (matches != 1) }
' "$output/Packages")
filename=$(awk '/^Filename: / { print $2 }' <<< "$stanza")
signed_deb_sha=$(awk '/^SHA256: / { print $2 }' <<< "$stanza")
if [[ $filename != "pool/main/r/$package/${package}_${version}_${architecture}.deb" ||
      $signed_deb_sha != "$deb_sha" ]]; then
    echo "Signed package record did not match the pinned release" >&2
    exit 1
fi
printf 'package=%s\nversion=%s\narchitecture=%s\npackage_url=%s/%s\n' \
    "$package" "$version" "$architecture" "$archive" "$filename"

deb="$output/${filename##*/}"
download "$archive/$filename" "$deb"
printf 'package_sha256=%s\n' "$deb_sha"
printf '%s  %s\n' "$deb_sha" "$deb" | sha256sum --check
[[ $(dpkg-deb -f "$deb" Package) == "$package" ]]
[[ $(dpkg-deb -f "$deb" Version) == "$version" ]]
[[ $(dpkg-deb -f "$deb" Architecture) == "$architecture" ]]
dpkg-deb -x "$deb" "$output/extracted"
sha256sum "$output/extracted/usr/bin/rpichecksum"
