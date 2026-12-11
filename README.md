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

## Download

Download CloakFrame 2 from the [releases page](https://github.com/nyabi-gh/CloakFrame/releases):
the installer for Windows, the archive/DMG for macOS, or the `.AppImage` for Linux.

| Platform | Requires |
| --- | --- |
| **Windows** | Windows 10 version 1903 or later, 64-bit (x64) |
| **macOS** | macOS 15 or later, Apple silicon |
| **Linux** | x86_64 with glibc 2.39 or later, such as Ubuntu 24.04, Debian 13, Fedora 43, or Arch |

On Linux, make the AppImage executable first:
`chmod +x CloakFrame-*-Linux-x86_64.AppImage`. On systems without FUSE, run it with
`APPIMAGE_EXTRACT_AND_RUN=1`.

CloakFrame checks for signed updates and installs them only after you agree (automatic updates
are active on Windows and Linux; see [docs/PREVIEW_NOTES.md](docs/PREVIEW_NOTES.md) for current
preview packaging details).

> [!NOTE]
> **Coming from CloakFrame 1.x:** CloakFrame 1.x does not update to 2 — install CloakFrame 2 as
> a new app. It installs alongside 1.12.1 without touching 1.12.1's settings or files. CloakFrame 2
> starts with its own default settings and automatically reuses detection models that 1.12.1
> already downloaded. See [docs/CHANGES_FROM_1.12.md](docs/CHANGES_FROM_1.12.md) for every
> behavioral difference.

## How it works

1. **Drop** photos, videos, or whole folders into the window (or click **Add…**).
2. **Choose** what to hide — faces, license plates, or both — and how: solid fill (default),
   mosaic, blur with soft edges, or an image of your own. Adjust the shape (rectangle or ellipse
   for fill, mosaic, and blur) and coverage (narrow, standard, or wide) with a live preview.
3. **Start.** CloakFrame saves anonymized copies to the output folder. Your originals are never
   modified.

**Review before saving** is on by default. Items waiting for review are saved in a session so you
can inspect photos and videos at your own pace — even after closing and reopening the app —
exclude false detections, add missed boxes or manual video tracks, preview masks (`Space` for
photos, `M` for videos), and approve (`Cmd/Ctrl+Enter`). A headless CLI (`cloakframe-cli`) is also
included for batch runs and scripted review; see [CONTRIBUTING.md](CONTRIBUTING.md).

> [!IMPORTANT]
> Automatic detection is not perfect. Check the results before you share them. Items with
> unresolved detection warnings are held for review even when **Review before saving** is off.

## Privacy

- **Nothing is uploaded.** Photos and videos are processed locally on your computer only.
- **Metadata is removed.** Saved photos carry no location, camera, or other embedded metadata
  unless you enable **Keep camera metadata** in Settings (which keeps only an allowlist of camera,
  lens, orientation, exposure, and capture time). Location (GPS) requires a separate opt-in, and
  serial numbers, owner/author names, thumbnails, XMP, and IPTC data are never kept. Videos strip
  container metadata, chapters, subtitles, and GPS tracks.
- **Originals are never copied verbatim.** Even exporting an item without anonymization re-encodes
  it under the same metadata policy and marks it explicitly. Outputs are written to hidden temporary
  files in the destination folder and never overwrite existing files.
- **Crash dumps are disabled** in release builds so unprocessed pixels are not written to disk on a
  crash.
- **Audio is kept unless you remove it.** Voices and other sounds in a video are not anonymized.
  Turn on **Remove audio from videos** in Settings to save videos without sound; when a run keeps
  audio, the result says so.
- **Four kinds of network requests, nothing else:**
  1. Downloading a pinned detection model from GitHub after you accept its terms.
  2. On Linux x86_64, optionally downloading the NVIDIA CUDA GPU pack from GitHub/PyPI after you
     accept NVIDIA's terms.
  3. Checking the update feed at startup (you can turn this off in the Help menu).
  4. Downloading a signed update package after you approve it.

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

**Nothing was detected.** Try increasing **Sensitivity** or switching the face model in Settings,
and make sure **Faces** or **License plates** is checked. You can always add missed areas or video
tracks by hand in review.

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
