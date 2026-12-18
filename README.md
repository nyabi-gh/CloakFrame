<p align="center">
  <img src="assets/icons/cloakframe-512.png" width="112" alt="CloakFrame icon">
</p>

<h1 align="center">CloakFrame</h1>

<p align="center">
  Hide faces and license plates in your photos and videos — entirely on your own computer.
</p>

<p align="center">
  <a href="https://github.com/nyabi-gh/CloakFrame/releases/latest"><img src="https://img.shields.io/github/v/release/nyabi-gh/CloakFrame?style=flat-square&color=6366f1" alt="Latest release"></a>
  <a href="https://github.com/nyabi-gh/CloakFrame/releases"><img src="https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Fnyabi-gh%2FCloakFrame%2Fdownload-badge%2Fdownloads.json&style=flat-square" alt="Downloads"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-6366f1?style=flat-square" alt="License"></a>
</p>

[한국어 사용 안내](docs/USAGE.ko.md) · [Documentation](docs/README.md) ·
[2.0.0 release notes](docs/RELEASE_NOTES.md) · [Changelog](CHANGELOG.md#200)

![A photo in New Task with face detection, mosaic strength and review before saving selected](docs/images/workspace-en.png)

This guide covers **CloakFrame 2.0.0**. The screenshot shows a public NASA photo
with **Mosaic** selected. New installations start with **Faces** and **Fill**.

## Download

Get [CloakFrame 2.0.0](https://github.com/nyabi-gh/CloakFrame/releases/tag/v2.0.0) for your computer.
[Verify a download](https://github.com/nyabi-gh/CloakFrame/releases/download/v2.0.0/SHA256SUMS.txt)

| Download | Requirements | Install |
| --- | --- | --- |
| [Windows Setup](https://github.com/nyabi-gh/CloakFrame/releases/download/v2.0.0/CloakFrame-2.0.0-Windows-x64-Setup.exe) | Windows 10 version 1903 or later, 64-bit (x64) | Run the installer. SmartScreen may warn because the installer has no Authenticode signature. |
| [macOS DMG](https://github.com/nyabi-gh/CloakFrame/releases/download/v2.0.0/CloakFrame-2.0.0-macOS-arm64.dmg) | macOS 15 or later, Apple silicon | Drag **CloakFrame 2** to Applications. |
| [Linux AppImage](https://github.com/nyabi-gh/CloakFrame/releases/download/v2.0.0/CloakFrame-2.0.0-Linux-x86_64.AppImage) | x86_64 with glibc 2.39 or later, including Ubuntu 24.04, Debian 13 and Fedora 43 | Make the AppImage executable and run it. |

On Linux, make the AppImage executable first:
`chmod +x CloakFrame-*-Linux-x86_64.AppImage`. On systems without FUSE, run it with
`APPIMAGE_EXTRACT_AND_RUN=1`.

Windows and Linux check for signed updates and install them only after you agree.
This includes updating from a 2.0 preview. The macOS app and DMG are Developer ID signed and
notarized. Quit the preview before installing the DMG. Download future Mac updates manually.

> [!NOTE]
> **Coming from CloakFrame 1.x:** CloakFrame 1.x does not update to 2 — install CloakFrame 2 as
> a new app. It installs alongside 1.12.1 without touching 1.12.1's settings or files. CloakFrame 2
> starts with its own default settings and automatically reuses detection models that 1.12.1
> already downloaded. See [docs/CHANGES_FROM_1.12.md](docs/CHANGES_FROM_1.12.md) for every
> behavioral difference.

## How it works

1. **Add files.** Drop photos, videos, or folders into the window, or use **Choose Files…** or
   **Choose Folder…**. Use **Add…** to extend a batch. Click a photo or video in the grid or list
   to preview the original. Use `←` and `→` to browse and `Esc` to return. Videos show their first
   frame. Select an audio or photo metadata notice to change what the copies will keep.
2. **Choose what to hide.** Select faces, license plates, or both. Choose solid fill (the
   default), mosaic, soft-edged blur, or your own image. Expand **Show example** to compare
   the mask on a sample photo. When you add files, the workspace lists any missing models
   and their terms. You can also get them in **Settings → Detection models**.
3. **Check the output folder and press Start.** With **Review before saving** on by default,
   CloakFrame analyzes the inputs and saves **Reviews** for later. Keep the originals in place.
   With review off, it saves copies automatically when there are no unresolved problems.
   Your originals stay intact.
4. **Review and save.** **Start Review** opens the editor for a single pending file or a queue
   for a batch. Match numbered areas to the list, exclude false detections, and draw missed
   areas or video tracks. Zoom in, step through video frames, and toggle **Preview** or hold
   `Space` for photos and `M` for videos. **Mask during playback** controls what you see while
   the video is playing. Use **Approve and Save** or `Cmd/Ctrl+Enter` to save.
5. **Check the saved files.** In a mixed batch, use **Check before sharing** to find copies
   saved with warnings or exported without anonymization. For a single saved file, turn on
   **Compare with original** to see both versions side by side. Video comparison shows only
   the first frame. Open the saved video and play it to the end, including the audio.

The headless CLI (`cloakframe-cli`) supports batch runs and scripted review.
See [CONTRIBUTING.md](CONTRIBUTING.md).

> [!IMPORTANT]
> Automatic detection is not perfect. Check the results before you share them. Items with
> unresolved detection warnings are held for review even when **Review before saving** is off.

## Privacy

- **Local processing.** CloakFrame processes your media on this computer and does not upload it.
  Saved reviews contain file paths, detections and decisions. Choose a private output folder
  if you want to keep results out of shared or synced locations.
- **Metadata is removed.** Saved photos carry no location, camera, or other embedded metadata
  unless you enable **Preserve selected EXIF metadata** in Settings → Output. This keeps only
  selected camera, lens, orientation, exposure, and capture time tags. Location (GPS) requires a
  separate opt-in. CloakFrame discards serial numbers, owner and author names, thumbnails, XMP,
  and IPTC data. It removes container metadata, chapters, subtitles, and GPS tracks from videos.
- **Originals are never copied verbatim.** Even exporting an item without anonymization re-encodes
  it under the same metadata policy and marks it explicitly. Outputs are written to temporary
  files in the destination folder and never overwrite existing files.
- **Crash dumps are disabled** in release builds so unprocessed pixels are not written to disk on a
  crash.
- **Audio is kept unless you remove it.** Voices and other sounds in a video are not anonymized.
  Turn on **Remove audio from videos** in Settings → Output to save videos without sound.
  The input list, review queue, and results indicate when the settings retain audio.
- **Four kinds of network requests, nothing else:**
  1. Downloading a pinned detection model from GitHub after you accept its terms.
  2. On Linux x86_64, optionally downloading the NVIDIA CUDA GPU pack from GitHub/PyPI after you
     accept NVIDIA's terms.
  3. Checking the update feed on Windows and Linux (disable startup checks in Settings → General).
  4. Downloading an update package on those platforms after you approve it.

## Supported files

| | Formats |
| --- | --- |
| Photos | JPG, PNG, BMP, TIFF, WebP (8-bit and 16-bit; preserves sRGB, Display P3, and Adobe RGB color profiles; CMYK and JPEG-compressed TIFF are refused) |
| Videos | MP4, MOV, M4V, WebM — H.264, HEVC, VP8, or VP9, 8-bit SDR |
| Output video | MP4 — H.264 or HEVC |

10-bit and HDR videos are not supported yet.

CloakFrame detects small faces in large photos and videos using overlapping tiles by default. It
uses CoreML on macOS (Apple silicon), DirectML on Windows, and an optional NVIDIA CUDA GPU pack on
Linux x86_64 (CPU by default), falling back to the CPU automatically if an accelerator fails.
Video encoding uses hardware encoders (VideoToolbox, NVENC, QSV, VAAPI) where available and falls
back to software encoding otherwise. The app is available in English, Korean, and Japanese.

## FAQ

**Nothing was detected.** An automatic run can still save a copy with no areas hidden. Check
the selected detectors, try increasing **Sensitivity** in Settings → Detection and start a new
task with **Review before saving** enabled. Draw any missed areas or video tracks by hand.

**Can I finish a review later?** Open **Reviews** and select a saved session. A session keeps
the analysis and completed decisions. Leaving the editor can discard unapproved edits.
If the session could not be saved or the source file changed, start a new task.

**A video will not start.** HDR and 10-bit videos are not supported. Videos with rare legacy audio
codecs (such as QDesign or QCELP) can still be processed by turning on **Remove audio from videos**
in Settings. If you built CloakFrame from source, see
[CONTRIBUTING.md](CONTRIBUTING.md#build-and-test) for where it finds FFmpeg.

**Can I use custom ONNX models?** CloakFrame 2 loads only its pinned detection models, verified by
SHA-256 hash on every load.

**I used CloakFrame 1.x or Redactly before.** Install CloakFrame 2 as a new app; it runs beside
1.12.1 without altering it. Settings start fresh, while previously downloaded models are reused
automatically.

## License

CloakFrame's source code is licensed under the [Apache License 2.0](LICENSE).

Bundled `ffmpeg` and `ffprobe` binaries are built from source for CloakFrame
([tools/ffmpeg](tools/ffmpeg)) under the GNU General Public License, version 2 or later, and each
release carries their corresponding source archive. The Windows package includes Microsoft's
Windows ML runtime under Microsoft's terms.

Detection models are downloaded on first use and keep their own terms: **YOLO5Face-n** (default
face model) is for **non-commercial use only**, while **YuNet** and the **license-plate model**
are MIT-licensed. Full third-party notices are in [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt)
and in the app's About window.

## Contributing

Bug reports and pull requests are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md) to build and
test CloakFrame. Report security issues privately as described in [SECURITY.md](SECURITY.md).
