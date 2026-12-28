CloakFrame 2.0.0 brings the Rust rewrite to the desktop. Hide faces and license
plates in photos and videos, check each mask and save separate copies on your computer.

**한국어** · 얼굴과 번호판을 가릴 영역을 직접 확인하고, 저장한 사본을 원본과 비교할 수 있습니다.
1.x 사용자는 2.0을 별도로 설치해 주세요. [한국어 사용 안내](https://github.com/nyabi-gh/CloakFrame/blob/main/docs/USAGE.ko.md)

## Download and install

These notes describe the planned `v2.0.0` packages. Check [GitHub Releases](https://github.com/nyabi-gh/CloakFrame/releases)
for published downloads. If you have [preview.4](https://github.com/nyabi-gh/CloakFrame/releases/tag/v2.0.0-preview.4),
follow the installation instructions on that page.

| System | File under **Assets** | Install |
| --- | --- | --- |
| Windows 10 version 1903 or later, x64 | `CloakFrame-2.0.0-Windows-x64-Setup.exe` | Run Setup to install **CloakFrame 2** for your account. The installer has no Authenticode signature, so SmartScreen may warn. |
| macOS 15 or later, Apple silicon | `CloakFrame-2.0.0-macOS-arm64.dmg` | Open the disk image and drag **CloakFrame 2** to Applications. |
| Linux x86_64, glibc 2.39 or later | `CloakFrame-2.0.0-Linux-x86_64.AppImage` | Run `chmod +x CloakFrame-2.0.0-Linux-x86_64.AppImage`. Without FUSE, use `APPIMAGE_EXTRACT_AND_RUN=1`. |

**From 1.x** · Install 2.0 separately. You can keep 1.12.1. Settings start fresh and
compatible detection models are reused. [Changes from 1.12.1](https://github.com/nyabi-gh/CloakFrame/blob/main/docs/CHANGES_FROM_1.12.md)

**From a 2.0 preview** · On Windows and Linux, accept the signed update once the app offers it. On macOS, quit **CloakFrame Preview** and install the DMG manually.
Mac updates require a new download.

## What's new

- **Check your files before starting.** Choose files or a folder in the center of New Task,
  or drop them into the window. Click a grid or list item to view the original. Use `←` and `→`
  to browse, then press `Esc` to return. Videos show their first frame. Select an audio
  or metadata notice to change what the copies keep, then return to the same files.
  Choose faces or plates and expand **Show example** to compare Fill, Mosaic, Blur and a custom image.
- **Review on your schedule.** Open a pending review after restarting. Keep the originals in
  place. Match numbered boxes to the list, draw missed areas and adjust video tracks by frame.
  Approve your changes before leaving the editor. A reopened session lists unfinished items.
- **Save a batch.** Adjust the mask style for the remaining items. **Approve Ready** skips
  known name conflicts, unresolved warnings and retries. Check the suggested filename
  when a name is already in use. The app confirms exports with warnings or without masking
  again if you change the name.
- **Detection and tracking.** Overlapping tiles help find small faces. Video tracking reconnects
  moving subjects across gaps and respects scene changes. Linux offers an optional NVIDIA GPU pack.
- **Verify saved copies.** Open a saved item in the queue or choose **Compare** in a batch
  result. Inspect the original and copy with a movable divider or side by side.
  Use the arrow keys on the divider and video timeline. In mixed batches, **Check before
  sharing** finds exports with warnings or without anonymization.

## Before sharing

Automatic detection can miss people and plates. **Review before saving** is on by default.
Automatic saving can produce a copy with no areas hidden when there are zero detections.
Video comparison shows the first frame only. Play the entire saved video and check its audio.
Voices remain unless you enable **Settings → Output → Remove audio from videos**.
Photo metadata is removed by default. HDR and 10-bit video inputs are unsupported.

## Release files

Use `SHA256SUMS.txt` to verify the downloads. The package list includes `native.toml`
and a CycloneDX inventory for each platform. The bundled ffmpeg and
ffprobe use FFmpeg 9.0.2 with x264 and x265 under GPL-2.0-or-later. Their corresponding source archive is
`CloakFrame-FFmpeg-9.0.2-1-source.tar`. Installing or using the Windows build means agreeing to Microsoft's Windows ML runtime
terms in [THIRD_PARTY_NOTICES.txt](https://github.com/nyabi-gh/CloakFrame/blob/main/THIRD_PARTY_NOTICES.txt).

[English guide](https://github.com/nyabi-gh/CloakFrame/blob/main/README.md#how-it-works) ·
[Changelog](https://github.com/nyabi-gh/CloakFrame/blob/main/CHANGELOG.md#200) ·
[Report a problem](https://github.com/nyabi-gh/CloakFrame/issues) ·
[Report a security issue privately](https://github.com/nyabi-gh/CloakFrame/security/advisories/new)
