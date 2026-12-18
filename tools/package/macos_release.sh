#!/usr/bin/env bash
# Run on the signing Mac, using the macos artifact from the successful tag build.
# The Developer ID private key and the asc profile stay in the local keychain.
set -euo pipefail

if [[ $# != 2 ]]; then
    echo "Usage: macos_release.sh <macOS bundle zip> <output directory>" >&2
    exit 2
fi
zip=$1
out=$2
root=$(cd "$(dirname "$0")/../.." && pwd)
version=$(python3 -I -c 'import sys,tomllib; print(tomllib.load(open(sys.argv[1], "rb"))["workspace"]["package"]["version"])' "$root/Cargo.toml")
if [[ ! "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ || "${zip##*/}" != "CloakFrame-$version-macOS-arm64.zip" ]]; then
    echo "Expected the stable macOS archive matching Cargo.toml" >&2
    exit 1
fi
name="CloakFrame-$version-macOS-arm64.dmg"
if [[ -e "$out/$name" ]]; then
    echo "$out/$name already exists" >&2
    exit 1
fi
identity=${DEVELOPER_ID_APPLICATION:-}
if [[ -z "$identity" ]]; then
    identity=$(security find-identity -v -p codesigning | awk '/"Developer ID Application:/ {print $2}')
    if [[ ! "$identity" =~ ^[0-9a-fA-F]{40}$ ]]; then
        echo "Select one Developer ID Application identity with DEVELOPER_ID_APPLICATION" >&2
        exit 1
    fi
fi
command -v asc >/dev/null
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
stage="$work/volume"
app="$stage/CloakFrame 2.app"
plist="$app/Contents/Info.plist"
ditto -x -k "$zip" "$work/unpacked"
mkdir "$stage"
mv "$work/unpacked/CloakFrame 2.app" "$app"
codesign --verify --deep --strict "$app"
test "$(plutil -extract CFBundleIdentifier raw "$plist")" = com.cloakframe.app.v2
test "$(plutil -extract CFBundleShortVersionString raw "$plist")" = "$version"
test "$(plutil -extract CFBundleVersion raw "$plist")" = "$version"
test "$(lipo -archs "$app/Contents/MacOS/cloakframe")" = arm64
cmp "$root/assets/icons/CloakFrame.icns" "$app/Contents/Resources/CloakFrame.icns"

# Keep library validation on. The app and all of its nested code share one team.
for code in libonnxruntime.dylib ffmpeg ffprobe; do
    codesign --force --sign "$identity" --timestamp --options runtime "$app/Contents/MacOS/$code"
done
codesign --force --sign "$identity" --timestamp --options runtime \
    --entitlements "$root/packaging/macos/entitlements.plist" "$app"
codesign --verify --strict --deep "$app"
codesign -dv --verbose=4 "$app" 2>&1 | grep '^Authority=Developer ID Application:' >/dev/null
"$app/Contents/MacOS/ffmpeg" -hide_banner -version >/dev/null
"$app/Contents/MacOS/ffprobe" -hide_banner -version >/dev/null

notarize() {
    local archive=$1 target=$2
    asc notarization submit --file "$archive" --wait --timeout 1h --output json
    xcrun stapler staple "$target"
    xcrun stapler validate "$target"
}

# A ticket on the copied app also works when the disk image is no longer mounted.
ditto -c -k --keepParent "$app" "$work/CloakFrame-$version.zip"
notarize "$work/CloakFrame-$version.zip" "$app"
spctl --assess --type execute "$app"
ln -s /Applications "$stage/Applications"
hdiutil create -fs HFS+ -format UDZO -volname "CloakFrame $version" \
    -srcfolder "$stage" "$work/$name"
codesign --sign "$identity" --timestamp "$work/$name"
notarize "$work/$name" "$work/$name"
codesign --verify --strict "$work/$name"
spctl --assess --type open --context context:primary-signature "$work/$name"
hdiutil verify "$work/$name"
mv "$work/$name" "$out/$name"
echo "$out/$name"
