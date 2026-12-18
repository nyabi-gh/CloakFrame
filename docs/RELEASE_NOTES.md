CloakFrame 2.0.0 is the first stable release of the Rust rewrite. Hide faces and license
plates in photos and videos, check each mask and save separate copies on your computer.

**한국어** · 얼굴과 번호판을 가릴 영역을 직접 확인하고, 저장한 사본을 원본과 비교할 수 있습니다.
1.x 사용자는 2.0을 별도로 설치해 주세요. [한국어 사용 안내](https://github.com/nyabi-gh/CloakFrame/blob/v2.0.0/docs/USAGE.ko.md)

## Download and install

| System | Download | Install |
| --- | --- | --- |
| Windows 10 version 1903 or later, x64 | [Setup](https://github.com/nyabi-gh/CloakFrame/releases/download/v2.0.0/CloakFrame-2.0.0-Windows-x64-Setup.exe) | Installs **CloakFrame 2** for your account. The installer has no Authenticode signature, so SmartScreen may warn. |
| macOS 15 or later, Apple silicon | [DMG](https://github.com/nyabi-gh/CloakFrame/releases/download/v2.0.0/CloakFrame-2.0.0-macOS-arm64.dmg) | Open the Developer ID signed and notarized disk image. Drag **CloakFrame 2** into Applications. |
| Linux x86_64, glibc 2.39 or later | [AppImage](https://github.com/nyabi-gh/CloakFrame/releases/download/v2.0.0/CloakFrame-2.0.0-Linux-x86_64.AppImage) | Run `chmod +x CloakFrame-2.0.0-Linux-x86_64.AppImage`. Without FUSE, use `APPIMAGE_EXTRACT_AND_RUN=1`. |

**From 1.x** · Install 2.0 separately. You can keep 1.12.1. Settings start fresh and
compatible detection models are reused. [Changes from 1.12.1](https://github.com/nyabi-gh/CloakFrame/blob/v2.0.0/docs/CHANGES_FROM_1.12.md)

**From a 2.0 preview** · Windows and Linux offer the stable version through the signed
update feed. On macOS, quit **CloakFrame Preview** and install the DMG manually.
Mac updates require a new download.

## What's new

- **Check your files before starting.** Drop files or folders into the workspace. Click an item
  in the grid or list to see the original, use `←` and `→` to browse, then press `Esc` to return.
  Choose faces or plates and expand **Show example** to compare Fill, Mosaic, Blur and a custom image.
- **Review on your schedule.** Open a pending review after restarting. Keep the originals in
  place. Match numbered boxes to the list, draw missed areas and adjust video tracks by frame.
  Approve your changes before leaving the editor.
- **Detection and tracking.** Overlapping tiles help find small faces. Video tracking reconnects
  moving subjects across gaps and respects scene changes. Linux offers an optional NVIDIA GPU pack.
- **Verify saved copies.** Compare a single result with its original and filter mixed batches
  to find exports with warnings or without anonymization.

## Before sharing

Automatic detection can miss people and plates. **Review before saving** is on by default.
Automatic saving can produce a copy with no areas hidden when there are zero detections.
Video comparison shows the first frame only. Play the entire saved video and check its audio.
Voices remain unless you enable **Settings → Output → Remove audio from videos**.
Photo metadata is removed by default. HDR and 10-bit video inputs are unsupported.

## Release files

The [checksums](https://github.com/nyabi-gh/CloakFrame/releases/download/v2.0.0/SHA256SUMS.txt),
`native.toml` and three CycloneDX inventories accompany the downloads. The bundled ffmpeg and
ffprobe use FFmpeg 9.0.2 with x264 and x265 under GPL-2.0-or-later. Their
[corresponding source](https://github.com/nyabi-gh/CloakFrame/releases/download/v2.0.0/CloakFrame-FFmpeg-9.0.2-1-source.tar)
is included. Installing or using the Windows build means agreeing to Microsoft's Windows ML runtime
terms in [THIRD_PARTY_NOTICES.txt](https://github.com/nyabi-gh/CloakFrame/blob/v2.0.0/THIRD_PARTY_NOTICES.txt).

[English guide](https://github.com/nyabi-gh/CloakFrame/blob/v2.0.0/README.md#how-it-works) ·
[Changelog](https://github.com/nyabi-gh/CloakFrame/blob/v2.0.0/CHANGELOG.md#200) ·
[Report a problem](https://github.com/nyabi-gh/CloakFrame/issues) ·
[Report a security issue privately](https://github.com/nyabi-gh/CloakFrame/security/advisories/new)
