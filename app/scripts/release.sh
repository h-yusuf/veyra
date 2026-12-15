#!/bin/sh
# Build the installer and stage a signed Sparkle feed and download pages for Git.
# Usage: sh app/scripts/release.sh [release-notes.md]
set -eu

notes="${1:-}"
if [ -n "$notes" ]; then
    case "$notes" in
        /*) ;;
        *) notes="$PWD/$notes" ;;
    esac
    test -f "$notes"
fi
cd "$(dirname "$0")/.."

plist=/usr/libexec/PlistBuddy
version=$("$plist" -c 'Print CFBundleShortVersionString' Info.plist)
build=$("$plist" -c 'Print CFBundleVersion' Info.plist)
bundle=$("$plist" -c 'Print CFBundleIdentifier' Info.plist)
public_key=$("$plist" -c 'Print SUPublicEDKey' Info.plist)
feed_url=$("$plist" -c 'Print SUFeedURL' Info.plist)
base_url=${feed_url%/*}
dmg="Veyra-$version-arm64.dmg"

if [ "$version" != "$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)" ]; then
    printf '%s\n' 'Cargo.toml and Info.plist must report the same version.' >&2
    exit 1
fi
if [ -e "../site/$dmg" ]; then
    printf 'The website already has %s. Increment the release version and build number.\n' "$dmg" >&2
    exit 1
fi

sparkle=$(sh scripts/sparkle.sh)
if [ "$("$sparkle/bin/generate_keys" --account "$bundle" -p)" != "$public_key" ]; then
    printf 'The Keychain key for %s does not match SUPublicEDKey.\n' "$bundle" >&2
    exit 1
fi

sh scripts/package.sh
stage=$(mktemp -d "$PWD/dist/.release.XXXXXX")
trap 'rm -rf "$stage"' EXIT
cp "dist/$dmg" "$stage/"
if [ -n "$notes" ]; then
    cp "$notes" "$stage/${dmg%.dmg}.md"
fi

"$sparkle/bin/generate_appcast" --account "$bundle" --maximum-versions 1 --maximum-deltas 0 \
    --link "$base_url/" --download-url-prefix "$base_url/" --embed-release-notes "$stage"

python3 - "$stage" ../site "$version" "$build" "$bundle" "$base_url" "$dmg" <<'PY'
import os
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

stage, site = map(Path, sys.argv[1:3])
version, build, bundle, base, dmg = sys.argv[3:]
ns = {'sparkle': 'http://www.andymatuschak.org/xml-namespaces/sparkle'}
source = stage / 'appcast.xml'
channel = ET.parse(source).find('channel')
item = channel.find('item')
enclosure = item.find('enclosure')
if (channel.findtext('sparkle:bundleIdentifier', namespaces=ns) != bundle
        or item.findtext('sparkle:version', namespaces=ns) != build
        or item.findtext('sparkle:shortVersionString', namespaces=ns) != version
        or enclosure.get('url') != f'{base}/{dmg}'
        or enclosure.get('length') != str((stage / dmg).stat().st_size)
        or not enclosure.get(f'{{{ns["sparkle"]}}}edSignature')
        or not re.search(r'<!-- sparkle-signatures:\s*edSignature: \S+', source.read_text())):
    sys.exit('The generated appcast does not match the signed installer.')

prior_feed = site / 'appcast.xml'
if prior_feed.exists():
    last_build = ET.parse(prior_feed).findtext('channel/item/sparkle:version', namespaces=ns)
    if int(build) <= int(last_build):
        sys.exit('CFBundleVersion must increase with each update.')

for filename in ('index.html', 'demo.html'):
    content = (site / filename).read_text()
    content, links = re.subn(r'href="Veyra-[0-9.]+-arm64\.dmg"', f'href="{dmg}"', content)
    content, labels = re.subn(r'<strong>v[0-9.]+</strong>', f'<strong>v{version}</strong>', content)
    if (links, labels) != (1, 1):
        sys.exit(f'Expected one version label and download link in {filename}.')
    (stage / filename).write_text(content)

for filename in (dmg, 'index.html', 'demo.html', 'appcast.xml'):
    os.replace(stage / filename, site / filename)
PY

printf 'Staged Veyra %s and signed appcast in site/.\n' "$version"
