> [2.0.0-preview.4](https://github.com/nyabi-gh/CloakFrame/releases/tag/v2.0.0-preview.4) is the latest public preview.
> **Since preview.4** describes changes in `main`. The installation instructions below
> apply to the published preview.

The CloakFrame 2 previews for macOS, Windows and Linux process photos and videos on your computer.
Check every saved copy before sharing. For video, watch the entire file and listen to the audio.

[한국어 사용 안내](https://github.com/nyabi-gh/CloakFrame/blob/main/docs/USAGE.ko.md) ·
[English guide](https://github.com/nyabi-gh/CloakFrame/blob/main/README.md#how-it-works) ·
[Changes from 1.12.1](https://github.com/nyabi-gh/CloakFrame/blob/main/docs/CHANGES_FROM_1.12.md)

## Since preview.4

- **New Task** has one area for files and a panel for detectors, mask previews and saving.
  Choose files or a folder in the center, or drag them into the window. Use **Add…** to
  extend a batch. In grid or list view, click an item to preview the original. Use `←` and `→`
  to browse, `+` and `-` to zoom, `0` to fit and `Esc` to return. Videos show their first frame.
  **Undo** restores the last removal. The audio and photo metadata notices describe the
  selected output settings and open them for editing.
  Download missing models after reviewing their terms. Open **Settings** at the top right.
  The black icon with a cream C and orange bar also appears in the workspace.
- **Mask styles** include Fill, Mosaic, Blur and Image. Mosaic strength increases from 1 to 9.
  Expand **Show example** to compare the original and masked sample. It also works with plates alone. A custom image works in photo and video tasks,
  previews, saved sessions and the CLI (`--method image --image FILE`).
- **Reviews** lets you return to pending items. Keep the original media in place.
  From the current results, **Start Review** opens a single pending file directly.
  A batch opens a list with warnings first. Match numbered boxes to the list, resize them
  with eight handles and check the video timeline at different zoom levels.
- **Review controls** include `F6` to switch panes and `Cmd/Ctrl+Enter` to approve and save.
  Hold `Space` on a photo or `M` on a paused video for a masked preview. **Mask during playback**
  affects playback in the editor. The app asks before leaving unapproved edits or active saves.
- **Saving a batch.** Change **Mask style** to adjust pending files in the same review.
  **Approve Ready** appears for two or more eligible items. It skips known name conflicts,
  unresolved warnings and items that need an individual retry.
  Each pending save reserves its output name. If an export with warnings or without masking
  needs another name, the app asks for confirmation again.
- **Results** show the saved filenames. Select a saved item in the queue to inspect the
  copy on disk. Use **Compare with original** or a batch row's **Compare** button for a
  split view or side-by-side comparison. Use the arrow keys on the divider or video timeline.
  Closing the preview returns focus to the item that opened it.
  For videos the comparison covers the first frame only. In a mixed batch,
  **Check before sharing** collects exports with warnings and exports without anonymization.
- **Layout and reliability.** Dialogs share a centered layout. The minimum window is 860×580.
  The mask preview adapts to the space below the menu, including the in-window Linux menu.
  Video tracking can reconnect moving subjects across larger gaps. Coarse-view checks on video
  tiles now use the photo thresholds. The reader limits oversized WebP profiles and early reads,
  rotated 4:2:2 JPEGs adjust their chroma axis and release builds disable crash dumps.
  Windows opens files using `ShellExecuteW` directly. Only Windows and Linux show the
  startup update check in Settings. Mac users install updates manually.
- **Command line.** The CLI also accepts `--method`, `--image`, `--mosaic-strength`,
  `--sensitivity` and `--remove-audio`. Mosaic uses a cell count of 4–12 on the command line.

## Installing the preview

[Get the preview packages](https://github.com/nyabi-gh/CloakFrame/releases/tag/v2.0.0-preview.4). In preview.4, open Settings from the gear at the foot of the sidebar or from the menu.

**Coming from 1.x?** Install CloakFrame 2 separately. You can keep using 1.12.1.
The new app starts with its own settings and reuses models it finds from the earlier installation.

| System | Package and updates |
| --- | --- |
| macOS 15 or later, Apple silicon | Extract the ZIP and move **CloakFrame Preview** to Applications. The app is ad-hoc signed and has no notarization. macOS may block the first launch. Install each preview manually. |
| Windows 10 version 1903 or later, x64 | Run Setup. It installs **CloakFrame 2** for your account. The installer has no Authenticode signature and SmartScreen may warn. The app verifies CloakFrame's signature before installing an approved update. |
| Linux x86_64, glibc 2.39 or later | Make the AppImage executable with `chmod +x CloakFrame-*-Linux-x86_64.AppImage`. Without FUSE, run it with `APPIMAGE_EXTRACT_AND_RUN=1`. Approved updates replace the AppImage after signature verification. Detection uses the CPU unless you install the optional NVIDIA GPU pack in Settings. |

Windows includes Microsoft's Windows ML runtime. Installing or using the app means agreeing
to Microsoft's terms for that runtime in `THIRD_PARTY_NOTICES.txt`, also available in About.

## Before sharing

**Review before saving** starts on. When you turn it off, a file with zero detections can be
saved with no areas hidden. Files with unresolved detection problems still require review.
Use **Settings → Output** to remove video audio or to choose which photo metadata to keep.
Voice recordings are kept by default. Photo location requires separate permission.

Supported videos are 8-bit SDR MP4, MOV, M4V and WebM with H.264, HEVC, VP8 or VP9.
For unsupported audio such as QDesign or QCELP, enable **Remove audio from videos** and start
again. Encoding uses VideoToolbox on macOS or NVIDIA or Intel hardware on Windows when available,
with a CPU fallback.

## Earlier previews and bundled tools

- Preview.2 added **Coverage** (narrow, standard or wide) and `--coverage`. The default destination
  is the CloakFrame folder under Pictures.
- Preview.3 added video processing. The included ffmpeg and ffprobe are built from FFmpeg 9.0.2
  with x264 and x265 under the GNU General Public License, version 2 or later. The corresponding
  source is `CloakFrame-FFmpeg-9.0.2-1-source.tar` in the release.
- Preview.4 added Linux, grouped settings, file removal and model downloads from the workspace.
  It also prevented hidden boxes from receiving clicks and added a short guard against accidental
  double-click approval when opening a file.

[Report an issue](https://github.com/nyabi-gh/CloakFrame/issues) with the app version, operating
system and the graphics line from About. Remove private file names and media first.
[Report security problems privately](https://github.com/nyabi-gh/CloakFrame/security/advisories/new).
