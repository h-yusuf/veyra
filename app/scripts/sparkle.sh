#!/bin/sh
# Locate the pinned, checksum-verified Sparkle distribution for release builds.
set -eu
cd "$(dirname "$0")/.."

version=2.11.0
checksum=34940e60a4f8a0b1c3bcbb8a6ecc15a0708b55d0b667e9a3bfc732df354bb89e
name="Sparkle-$version.tar.xz"
mkdir -p dist
cache="$PWD/dist"
archive="$cache/$name"
distribution="$cache/Sparkle-$version"
stage=$(mktemp -d "$cache/.sparkle.XXXXXX")
trap 'rm -rf "$stage"' EXIT

verified() {
    printf '%s  %s\n' "$checksum" "$1" | shasum -a 256 -c - >&2
}

if [ ! -f "$archive" ] || ! verified "$archive"; then
    curl --proto '=https' --proto-redir '=https' -fsSL \
        "https://github.com/sparkle-project/Sparkle/releases/download/$version/$name" -o "$stage/$name"
    verified "$stage/$name"
    mv "$stage/$name" "$archive"
fi

if [ ! -d "$distribution/Sparkle.framework" ]; then
    mkdir "$stage/distribution"
    tar -xJf "$archive" -C "$stage/distribution"
    mv "$stage/distribution" "$distribution"
fi

printf '%s\n' "$distribution"
