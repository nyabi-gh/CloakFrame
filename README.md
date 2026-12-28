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
[Preview notes](docs/PREVIEW_NOTES.md) · [Changelog](CHANGELOG.md#200)

**[Download 1.12.1](https://github.com/nyabi-gh/CloakFrame/releases/tag/v1.12.1)** · [Try 2.0.0-preview.4](https://github.com/nyabi-gh/CloakFrame/releases/tag/v2.0.0-preview.4) · [Build the current app](CONTRIBUTING.md#build-and-test)

This guide shows **CloakFrame 2 on `main`**. The published preview predates the new workspace
and original viewer. For the current stable release, see the [1.12.1 guide](https://github.com/nyabi-gh/CloakFrame/blob/v1.12.1/README.md).

![A photo in New Task with face detection, mosaic strength and review before saving selected](docs/images/workspace-en.png)

The screenshot uses a public NASA photo with **Mosaic** selected. New installations start
with **Faces**, **Fill** and **Review before saving**.

## Download

CloakFrame 2.0.0 is in development. These downloads are for **2.0.0-preview.4**.

| Platform | Preview package | Installation |
| --- | --- | --- |
| Windows 10 version 1903 or later, x64 | [Setup](https://github.com/nyabi-gh/CloakFrame/releases/download/v2.0.0-preview.4/CloakFrame-2.0.0-preview.4-Windows-x64-Setup.exe) | Run the installer. It has no Authenticode signature, so SmartScreen may warn. |
| macOS 15 or later, Apple silicon | [ZIP](https://github.com/nyabi-gh/CloakFrame/releases/download/v2.0.0-preview.4/CloakFrame-Preview-2.0.0-preview.4-macOS-arm64.zip) | Extract **CloakFrame Preview** and move it to Applications. The preview is ad-hoc signed and has no Apple notarization. macOS may block its first launch. |
| Linux x86_64, glibc 2.39 or later | [AppImage](https://github.com/nyabi-gh/CloakFrame/releases/download/v2.0.0-preview.4/CloakFrame-2.0.0-preview.4-Linux-x86_64.AppImage) | Make the file executable with `chmod +x CloakFrame-*-Linux-x86_64.AppImage`. Without FUSE, set `APPIMAGE_EXTRACT_AND_RUN=1` when launching it. |

Windows and Linux verify signed updates and install them only after you agree.
On macOS, download and install each version manually.

**Coming from 1.x?** Install CloakFrame 2 separately. You can keep using 1.12.1.
The new app starts with its own settings and reuses compatible detection models you
already downloaded. See [changes from 1.12.1](docs/CHANGES_FROM_1.12.md).

## How it works

1. **Add files.** Start in **New Task**. Use **Choose Files…** or **Choose Folder…** in the
   center of the workspace, or drop files or folders anywhere in the window.
   Use **Add…** to extend a batch. Click an item in the grid or list to preview the original.
   Use `←` and `→` to browse, `+` and `-` to zoom and `0` to fit. Videos show their first
   frame. Press `Esc` to return. If you remove the wrong file, choose **Undo** in the list.
   Audio and photo metadata notices describe what the copies will keep. Select a notice
   to change the setting, then choose **Done** to return to the batch.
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
   the video is playing. Changing **Mask style** during review affects the remaining files in
   that review. Use **Approve and Save** or `Cmd/Ctrl+Enter` to save. If a name is taken, check
   the suggested name before saving. Exports with warnings or without masking require
   confirmation again after a rename. **Approve Ready** appears for two or more eligible
   items. It skips unresolved warnings, known name conflicts and individual retries.
5. **Check the saved files.** Select a saved item in the queue to see the copy on disk.
   Turn on **Compare with original** or choose **Compare** in a batch result. Drag the divider
   or focus it and use `←` and `→`. The left side shows the original. Choose **Side by side**
   to see both images in full. Press `Esc` to close the comparison window.
   **Check before sharing** groups exports with warnings or without anonymization in mixed
   results. Video comparison shows only the first frame. Play the entire saved video and
   check the audio.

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

**Can I finish a review later?** Open **Reviews** and select a saved session. Only unfinished
items return. Look in the output folder for saved copies, including any renamed files.
Leaving the review can discard unapproved edits. If the session could not be saved or the
source file changed, start a new task.

**Why is a file missing from Ready?** The queue shows filters when it contains more than
one group. Check the item's status, resolve warnings, check any suggested filename or
retry an interrupted save individually. A save in progress reserves its chosen name
and appears under **Saved** only after the write succeeds.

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
