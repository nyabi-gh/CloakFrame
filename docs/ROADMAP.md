# Roadmap

Open work on CloakFrame 2, the Rust rewrite on `main`, most important first within each
section. The milestones, their completion criteria and the records behind them are in the
[plan](RUST_PORT_PLAN.md) (in Korean), section 8. Items are removed when they are done;
the commit that closes one says so. The 1.x roadmap is in this file's history:
`git show 78bff36:docs/ROADMAP.md`.

**Evidence rule.** An item is closed only when the value it is about reaches the user.
A field that is written but never read, or a fix that covers part of the cases, does not
close it. Check the caller and the full scope before recording a change of state.

## Packages and updates (M7)

- **Installers.** A Velopack installer for Windows, a Velopack AppImage for Linux, and a DMG
  signed with Developer ID and notarized. Each installs, runs offline, updates and
  uninstalls on a clean minimum supported OS, including a Windows 10 1903 VM. The Windows
  installer ([`tools/package/windows.ps1`](../tools/package/windows.ps1)) installs and
  uninstalls beside 1.12.1 without touching it or `%LocalAppData%\CloakFrameData`
  ([record](M7_WINDOWS.md)). The release workflow builds it, installs, opens and uninstalls
  it, and releases it without Authenticode, so SmartScreen warns on its first run (decision
  2026-10-30). It still needs the VM. [`tools/package/linux.sh`](../tools/package/linux.sh) builds
  the AppImage, and the release workflow opens it and starts it on Ubuntu 24.04, Debian 13,
  Fedora 43 and Arch ([record](M7_LINUX.md)); that job first passed on #106, merged on
  2026-11-10, and 2.0.0-preview.4 was its first release
  ([record](M7_RELEASE.md#네-번째-릴리스2026-11-11-linux)). It still needs a real Linux desktop.
- **Updates.** Velopack on Windows and Linux, Sparkle on macOS, reading the feed from this
  repository's `updates` pre-release. Updates are signed with new keys
  ([RELEASING](RELEASING.md#signing-keys)) and a downgrade is refused. The Windows and Linux
  app checks, downloads and installs an update only when the pinned key signed it, and a
  release build does not build without the key ([record](M7_UPDATES.md)). The release
  workflow signs the Windows package, and publishing the drafted release publishes the feed;
  2.0.0-preview.1 to preview.4 went out through it
  ([record](M7_RELEASE.md#네-번째-릴리스2026-11-11-linux)), and an installed preview.1 updated
  to preview.3 from that feed on Windows. On Linux an AppImage built with a test key updated in place on a GitHub runner and refused forged
  feeds and packages ([record](M7_LINUX.md)); the release workflow signs its package, and
  preview.4 put the first signed Linux feed on `updates`. It still needs Sparkle on macOS and a
  real Linux desktop.
- **GPU acceleration on Linux.** An NVIDIA GPU pack the user downloads after accepting NVIDIA's
  terms (ONNX Runtime's CUDA build and NVIDIA's libraries, 1.2 GB) runs detection on CUDA
  ([record](M7_ACCELERATORS.md)). It still needs a run on a real Linux machine and an older GPU,
  and a legal look at offering NVIDIA's terms this way. The Windows ML catalog providers were
  measured and left out.
- **Video in releases.** Build FFmpeg from pinned source tarballs so its corresponding
  source can be published (plan 10.1).
  [`tools/ffmpeg`](../tools/ffmpeg) builds only what the engine uses from the sources pinned in
  `native.toml`, and `ffmpeg.yml` put the builds and their source on the pre-release
  `ffmpeg-9.0.2-1` ([record](M7_FFMPEG.md#게시2026-11-06)). `native.toml` pins them, the macOS
  and Windows packages carry them with their notices, and each release and the `updates`
  release carry their source ([record](M7_FFMPEG.md#패키지에-넣기2026-11-06-m7-ffmpeg-bundle),
  merged in #101).
  2.0.0-preview.3 is the first release with video
  ([record](M7_RELEASE.md#세-번째-릴리스2026-11-08-영상)). On the maintainer's PC our build
  encodes on NVENC and QSV with the source's colour kept, and an installed preview.1 updated
  to preview.3 and saved a video
  ([record](M7_FFMPEG.md#실기기-하드웨어-인코드2026-11-08-m7-hw-encode)). Left to the driver
  (decision 2026-11-08): a DirectML session on an NVIDIA GPU crashes when
  `CUDA_VISIBLE_DEVICES` hides it, reproduced without CloakFrame.
- **Notices and terms.** Verify the three platform SBOMs and the tagged native manifest
  on the next published release ([workflow](../.github/workflows/release.yml)). The Microsoft
  license terms for the Windows ML runtime are in THIRD_PARTY_NOTICES, which the package
  and the About window carry; the installer shows no consent page (decision 2026-11-01,
  plan 10.1).
- **Model mirror** (plan 4.6). On 2026-11-08 GitHub answered HTTP 504 to release downloads for
  a long stretch: the default face model, on one person's repository, could not be downloaded
  from the app ([record](M6_UX.md#설정과-화면-배치-재검토2026-11-08-ui-settings)). CI now caches
  what its test jobs download (#107, [record](M7_LINUX.md#pr-106의-ci와-병합2026-11-09-11-10));
  the app still downloads its models from GitHub only.

## Verification and stable (M8)

- **Desktop workflow.** Review [the new workspace](UI_UX_REDESIGN.ko.md) in installed builds
  alongside the [user guide](USAGE.ko.md). At the minimum window size, add a folder, remove
  an item, open Settings from a privacy notice and return to the same task. Resume a mixed
  batch after a restart, approve a file under a different name, then open the saved copy.
  Check the native Settings menu and Windows click handling from #98 and #105. Earlier
  decisions are in [M6 UX](M6_UX.md#ui-다듬기2026-11-01).
- **Review accessibility.** Verify keyboard focus and spoken labels with Narrator and VoiceOver
  in the queue, editor, timeline and save confirmations. The local rendering checks exercise
  three languages and both themes. Native input and screen reader behavior still need testing.
- **Comparison with 1.12.1.** Detection quality and speed, long runs, and Windows DML on
  NVIDIA, Intel and AMD hardware.
- **Real operating systems.** Check input methods, HiDPI, file dialogs and remote desktop.
  Monitor network access during startup, review and export. Compare requests with the
  [documented operations](../README.md#privacy), including the optional Linux GPU download,
  and repeat offline with models installed and update checks disabled.
- **Japanese translations.** Messages under `## needs review` in
  `crates/cloakframe-app/assets/i18n/ja.ftl` are machine drafts that need a Japanese
  reviewer.

## After stable (M9)

- **HEIC and HDR input**, the first feature after the stable release.

## Waiting on upstream

- **macOS Dock Quit.** `winit` does not expose `applicationShouldTerminate:`, so Dock Quit
  and macOS logout bypass the app's close confirmation and session save. `Cmd+Q` works.
- **turbojpeg-sys CRT.** Windows debug builds warn `LNK4098` because turbojpeg-sys 1.2.0
  does not pass a CRT to libjpeg-turbo's CMake. Release builds are unaffected. Update
  `Cargo.lock` once a release carries the fix
  ([honzasp/rust-turbojpeg#43](https://github.com/honzasp/rust-turbojpeg/pull/43)) and
  check that Windows CI no longer warns.

## Accepted risk

**1.x clients stay on 1.x.** CloakFrame 2 is not offered to 1.x through their updaters
(plan 0.1), so they keep their version until the user installs 2 by hand.

**Shared Velopack cache on Linux** [CF-002 in the 1.x roadmap]. Velopack's default stores
packages under `/var/tmp`, which every account can write. CloakFrame 2 overrides this to
`$XDG_CACHE_HOME/cloakframe/updates` and verified in M7 that `/var/tmp/velopack` is not
created ([record](M7_LINUX.md#시험github-runner-ubuntu-2404-2026-11-09)). Another hostile local
account remains outside the threat model.
