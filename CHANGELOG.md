# Changelog

For earlier versions, see [GitHub Releases](https://github.com/nyabi-gh/CloakFrame/releases).

## 2.0.0

**Unreleased** · [Latest preview](https://github.com/nyabi-gh/CloakFrame/releases/tag/v2.0.0-preview.4) · [Changes since preview.4](docs/PREVIEW_NOTES.md#since-preview4)

CloakFrame 2 is a full rewrite in Rust. See [docs/CHANGES_FROM_1.12.md](docs/CHANGES_FROM_1.12.md)
for the complete technical list of behavioral changes from 1.12.1.

### Coming from 1.x

- CloakFrame 1.x does not auto-update to 2.0 — install CloakFrame 2 as a new app. It sits beside
  1.12.1 with its own settings and data folder (`%LocalAppData%\CloakFrameData` on Windows) while
  automatically reusing detection models 1.12.1 already downloaded.

### Highlights

- **App icon.** A cream C with an orange redaction bar on black identifies CloakFrame in the
  desktop launcher and the workspace toolbar.
- **Small-face tile detection:** photos and videos now run overlapping 640 px tiles in addition to
  the whole view by default, finding small faces that 1.12.1 missed while filtering magnified
  texture false positives against coarser views.
- **Saved post-run review sessions:** photos and videos waiting for review are stored in sessions
  (detections, track summaries, and decisions — never source pixels), so you can close the app and
  resume reviewing later without re-analyzing. Keep the original files in place. Unapproved
  edits are temporary.
- **Desktop workspace.** New Task opens with a centered prompt and file and folder buttons.
  The drop target appears as you drag files in. The grid shows whole photos. Click an item
  in the grid or list to see the original, use `←` and `→` to browse, and press `Esc` to return.
  Videos show their first frame. Expand **Show example** to check your settings on a sample.
  Audio and metadata notices open the relevant output settings. In short windows the example
  shrinks to keep the output folder and review checkbox visible above Start.
- **Updates in Settings.** The startup check appears on Windows and Linux. macOS uses
  manual updates and omits the inactive checkbox.
- **Privacy notices.** Tooltips and screen reader descriptions in New Task reflect
  the current choices for video audio, camera metadata and photo location.
- **Review tools.** Match numbered boxes to the list, zoom, preview masks and step through
  video frames. Use eight resize handles, `F6` to switch panes and `Cmd/Ctrl+Enter` to approve.
  Adjust the mask style for pending items. **Approve Ready** skips known name conflicts,
  failed saves and cancelled items. Pending renders reserve their chosen filenames. Saving
  with warnings or without masking asks for confirmation again after a name conflict.
  The app asks before leaving unsaved edits or active renders.
- **Results.** Review updates the matching batch once a copy is saved, including when a name
  conflict changes its destination. Filter mixed outcomes by **Check before sharing** to find
  copies saved with warnings or exported without anonymization. Open a saved item in the
  queue to see the actual copy. Compare it with the original using a movable divider or
  side by side. The divider and video timeline support arrow keys and accessibility actions.
  Video comparison uses the first frame.
- **Custom image masking everywhere:** mask photos and videos with your own PNG, JPEG, WebP, BMP,
  or TIFF image (with EXIF orientation, ICC conversion to sRGB, premultiplied downscaling, and
  live sample/editor previews).
- **Linux GPU acceleration:** optional NVIDIA CUDA GPU pack in Settings (or `cloakframe-cli
  gpu-pack fetch --accept-terms`).
- **Headless CLI:** `cloakframe-cli` supports batch runs, scripted review decisions, model/GPU-pack
  management, and matching masking, sensitivity, shape, coverage, and audio flags.

### Photos and masking

- **Mask styles.** Solid fill is the default and blur always uses soft edges. Moving the mosaic
  slider from 1 to 9 makes the blocks larger, from 12 cells to 4 across the shorter side.
  The default is 5 (8 cells). The CLI accepts the cell count directly.
- **Color management (D2):** preserves sRGB, Display P3, and Adobe RGB ICC profiles (embedding
  standard profiles and accurate EXIF `ColorSpace`), converts other profiles to sRGB, and reads
  BMP V5 embedded profiles.
- **Encoding and safety (D6, D9):** JPEG writes q92 with source chroma subsampling (swapping 4:2:2
  axes after 90°/270° EXIF rotation); lossy WebP writes q90; raw-byte source copying is removed.
  CMYK and JPEG-compressed TIFFs are refused instead of decoded with wrong colors.
- **Hardening:** guards against WebP `ICCP` preallocation bombs, reserves `MemoryBudget` before
  reading source bytes, rejects out-of-bounds manual photo areas, and preserves output folder ACLs
  and umask without copying originals into system temp directories (D4, D12).

### Video and tracking

- **Playback preview.** Switching to masked playback clears the original frame while the first
  new frame loads. Late frames and stop signals from previous playback are ignored.
- **Timeline and output verification (D1, P-3, P-4, P-5):** analyzes every frame of VFR videos
  without dropping frames, preserves source color matrix/range tags, duplicates edge rows/columns
  on odd dimensions instead of cropping, trims re-encoded audio accurately, and fully decodes
  encoded outputs before publishing.
- **Tracking and scene cuts (P-2, P-6):** 2-second reconnection, interpolation, and scene-cut
  boundary windows with extended constant-velocity reconnection (up to 6× box side) for steadily
  moving subjects; optimal Hungarian matching; smoothing never shrinks interpolated boxes;
  multi-frame fading flashes no longer trigger false cuts; fixed video-coordinate mosaic grids per
  track resist multi-frame reconstruction on still faces.
- **Source-built FFmpeg:** bundles FFmpeg 9.0.2 built from source with only the codecs CloakFrame
  uses, accompanied by its GPL source archive.

### Privacy, security, and updates

- Release builds disable OS crash dumps, verify every pinned model by SHA-256 on load, restrict
  model downloads to GitHub allowlisted HTTPS hosts, and check cancellation after `sync_all` before
  publishing.
- Windows and Linux verify signed updates (Ed25519) before installation. The Linux cache is
  under `$XDG_CACHE_HOME/cloakframe/updates`. The Windows Setup installer has no Authenticode signature.
- Linux uses [zbus 5.19.1](https://github.com/z-galaxy/zbus/releases/tag/zbus-5.19.1)
  for accessibility and file manager integration. This release fixes a D-Bus connection loss
  reported in RUSTSEC-2026-0724.
- The macOS packaging tools prepare a **CloakFrame 2** DMG for Developer ID signing and
  notarization. The current [Mac preview](docs/PREVIEW_NOTES.md#installing-the-preview)
  uses a ZIP. Mac updates are manual.
- The package workflow produces a CycloneDX inventory for each platform. The
  [release process](docs/RELEASING.md) covers the native dependency manifest, FFmpeg
  source and SHA-256 checksums.

## 1.12.1

### Fixed

- **Linux:** the AppImage starts again. Every AppImage from 1.11.0 to 1.12.0 failed to start. It now runs on Ubuntu 24.04, Debian 13, Fedora 43, Arch and other distributions with glibc 2.39 or later, and it reads TIFF and WebP photos on distributions that no longer ship the old libtiff.
- **Photo review:** Return no longer removes a box you have just added. It now toggles only detected boxes; remove an added box with Delete or by clicking it.
- **Video review:** Encode video now asks whether to place a dashed box that is still waiting to be placed, instead of encoding without it.
- **Video review:** when a gap at a scene cut was covered, unchecking the track before the cut also uncovered the frames after it. Each track now covers only its own side of the cut.

### Changed

- Windows and Linux builds use Qt 6.11.2, like the macOS build.

### Notes

- If you are on 1.11.3 or earlier and the app does not offer this update, download it from this page. Only 1.12.0 and later find new versions on their own.

## 1.12.0

### Highlights

- **macOS:** videos can be processed again. Since 1.11.0 the app refused its own bundled FFmpeg.
- **Audio:** a new **Remove audio from videos** option. Masking covers only the picture; when videos keep their audio, the results now say that voices are not anonymized.
- **Metadata:** **Preserve selected EXIF metadata** now keeps only camera, lens, orientation, capture time and exposure details. Location is kept only with the new **Also keep location (GPS)** option, which is off. Serial numbers and owner or author names are always removed.
- **Keyboard:** missed regions can be added and adjusted from the keyboard in photo and video review.

### Video tracking

- Short gaps at scene cuts are covered like gaps inside a track instead of being reported, and each gap is counted once, in frames of the video. On a test clip, warnings went from 33 to 4.
- Faces the detector missed for a few frames right after a scene cut are reported as tracking gaps instead of being left unmasked without a warning.
- With review off, a track with at least one confident detection is masked in every frame, not only in its confident ones.

### Review

- Video review asks before leaving: **Skip video** moves on to the next file, Esc and closing the window ask whether to skip this video, and **Cancel all** asks before stopping the run. Esc while drawing only stops drawing.
- Return never confirms a review dialog, and in File results it no longer opens the unredacted original.
- Retrying a file from File results no longer changes the main window's inputs, output folder or review setting, and the other files can still be reviewed afterwards.
- After clicking Undo or Redo, the keyboard stays on the photo.
- The video frame and the timeline have names for screen readers; placeholder text and the light theme's timeline marks have more contrast; an excluded track is drawn dotted instead of only in gray.

### Results and progress

- A run without warnings ends with "Done — no reported warnings", and says "Not reviewed" when review was off.
- Files of unsupported types, such as HEIC or MKV, are counted in the log instead of being skipped silently.
- The progress bar moves while a video is analyzed and encoded.
- A missing FFmpeg is reported once per run.
- A failed model download says why, and gives the link and the path to install the model by hand.
- Checking model files no longer freezes the window.

### Masking

- Ellipse masks always cover the whole detected box, and regions thinner than 2 pixels are filled instead of being left unchanged.
- Soft-edge masks are computed in parallel, which speeds up runs with soft edges on.
- If GPU acceleration fails in the middle of a run, detection continues on the CPU from the same file.

### Privacy and security

- Crash dumps are turned off, so they cannot capture the photos and videos being processed.
- FFmpeg opens inputs only as local files and never reaches the network.
- Files left in the output folder by a crashed run are cleaned up at the next start, and output folder paths are no longer kept after a run ends.
- Folder scans no longer follow NTFS junctions out of the chosen folder.
- A custom model is approved by the same digest the detector loads.
- An update that fails signature verification is refused, instead of the app pointing you to its download page.
- Update signatures now cover the version and file name, not only the package contents.

### Platforms and packaging

- Windows and Linux read TIFF and WebP photos.
- The Linux AppImage bundles FFmpeg. (This release's AppImage does not start; see 1.12.1.)
- Each release offers three downloads, named by version and platform, with their SHA-256 in the release notes.
- The app no longer shows release notes; the update prompt names the version.
- The Simplified Chinese translation was removed.
