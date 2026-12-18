#!/usr/bin/env bash
# Build without access to the Developer ID. Only previews distribute this ad-hoc ZIP.
# A stable build goes to macos_release.sh for signing, notarization and a DMG.
# Separate names and identifiers let 1.x, previews and 2.x coexist in Applications.
#
# ffmpeg and ffprobe are the build tools/ffmpeg makes, as manifests/native.toml pins it. It is
# GPL-2.0-or-later, so its licenses and build information go in Resources/FFmpeg, and the release
# carries its corresponding source (plan 10.1).
#
# The notices of the Rust crates linked into the app are made here by cargo-about
# (tools/about), which has to be installed. ONNX Runtime's license and its own third-party
# notices come from its release archive, beside the lib folder that holds the library.
#
# Usage: macos_bundle.sh <version> <cloakframe> <libonnxruntime.dylib> <ffmpeg> <out>
set -euo pipefail

version=$1
exe=$2
ort=$3
ffmpeg_dir=$(cd "$(dirname "$4")" && pwd)
out=$5
root=$(cd "$(dirname "$0")/../.." && pwd)

# CFBundleShortVersionString and CFBundleVersion take numbers only: 2.0.0-preview.1 is 2.0.0
# there.
short=${version%%-*}
if [[ ! "$short" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo "Unsupported bundle version: $version" >&2
    exit 1
fi
if [[ "$version" = "$short" ]]; then
    name="CloakFrame 2"
    identifier=com.cloakframe.app.v2
    prefix=CloakFrame
else
    name="CloakFrame Preview"
    identifier=com.cloakframe.app.preview
    prefix=CloakFrame-Preview
fi
ort_root=$(cd "$(dirname "$ort")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
app="$work/$name.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources/FFmpeg"

cp "$exe" "$app/Contents/MacOS/cloakframe"
cp "$ort" "$app/Contents/MacOS/libonnxruntime.dylib"
cp "$ffmpeg_dir/ffmpeg" "$ffmpeg_dir/ffprobe" "$app/Contents/MacOS/"
cp "$ffmpeg_dir/BUILDINFO.txt" "$ffmpeg_dir"/licenses/* "$app/Contents/Resources/FFmpeg/"
cp "$root/assets/icons/CloakFrame.icns" "$app/Contents/Resources/CloakFrame.icns"
cp "$root/LICENSE" "$root/THIRD_PARTY_NOTICES.txt" "$app/Contents/Resources/"
cp "$ort_root/LICENSE" "$app/Contents/Resources/ONNXRUNTIME_LICENSE.txt"
cp "$ort_root/ThirdPartyNotices.txt" "$app/Contents/Resources/ONNXRUNTIME_THIRD_PARTY_NOTICES.txt"
cargo about generate --locked --manifest-path "$root/crates/cloakframe-app/Cargo.toml" \
    --config "$root/tools/about/about.toml" --target aarch64-apple-darwin \
    --output-file "$app/Contents/Resources/RUST_CRATE_NOTICES.txt" "$root/tools/about/notices.hbs"

cat >"$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleDisplayName</key>
    <string>$name</string>
    <key>CFBundleExecutable</key>
    <string>cloakframe</string>
    <key>CFBundleIconFile</key>
    <string>CloakFrame</string>
    <key>CFBundleIdentifier</key>
    <string>$identifier</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleLocalizations</key>
    <array>
        <string>en</string>
        <string>ko</string>
        <string>ja</string>
    </array>
    <key>CFBundleName</key>
    <string>$name</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$short</string>
    <key>CFBundleVersion</key>
    <string>$short</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.photography</string>
    <key>LSMinimumSystemVersion</key>
    <string>15.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
EOF
plutil -lint "$app/Contents/Info.plist" >/dev/null

# Inside out, as codesign wants: the library and the tools first, then the app, which seals them.
for code in libonnxruntime.dylib ffmpeg ffprobe; do
    codesign --force --sign - --timestamp=none "$app/Contents/MacOS/$code"
done
codesign --force --sign - --timestamp=none "$app"
codesign --verify --strict --deep "$app"
"$app/Contents/MacOS/ffmpeg" -hide_banner -version >/dev/null
"$app/Contents/MacOS/ffprobe" -hide_banner -version >/dev/null

mkdir -p "$out"
zip="$(cd "$out" && pwd)/$prefix-$version-macOS-arm64.zip"
rm -f "$zip"
ditto -c -k --keepParent "$app" "$zip"
echo "$zip"
