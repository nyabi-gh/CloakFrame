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

- **2.0.0 publication.** The [published preview](https://github.com/nyabi-gh/CloakFrame/releases/tag/v2.0.0-preview.4)
  predates the redesigned workspace. The manual [packaging run](M7_RELEASE.md) checks
  the development build. The [tagged release](RELEASING.md#prepare-and-tag), signed
  packages, Apple notarization, publication and public update checks are still ahead.

- **Clean installs and upgrades.** Repeat offline launch, update and removal on the
  minimum supported systems, including a Windows 10 1903 VM, a physical Wayland desktop
  and macOS 15. The [release process](RELEASING.md#release-process) covers Windows
  Setup, the Linux AppImage and a notarized macOS DMG. See the existing
  [Windows](M7_WINDOWS.md) and [Linux](M7_LINUX.md) checks.
- **Updates.** Check the signed Windows and Linux feeds from an installed preview to the
  stable build on physical machines. Previous [Windows](M7_RELEASE.md) and
  [Linux](M7_LINUX.md) trials used earlier builds. The [client](M7_UPDATES.md) checks the
  pinned key and package hash. The shared feed currently offers preview.4. The new
  workflow only replaces it on stable publication. macOS 2.0.0 is planned as a manual
  DMG install. Plan and test signed Sparkle updates separately.
- **Velopack dependencies.** Upgrade the SDK and vpk together when a stable version
  drops `zip 8` and `derivative`. Recheck both installer and update paths, then retire
  their [advisory exceptions](M7_WINDOWS.md). The engine and fuzz targets use `zip 9`.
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

The [December 28 review](M8_REVIEW.ko.md) records the local macOS app runs, automated
minimum-size checks and the scope of the Linux tests. Repeat the workflow with the
release packages on the supported desktops.

- **Desktop workflow.** Review [the new workspace](UI_UX_REDESIGN.ko.md) in installed builds
  alongside the [user guide](USAGE.ko.md). At the minimum window size, add a folder, remove
  an item, open Settings from a privacy notice and return to the same task. Resume a mixed
  batch after a restart, approve a file under a different name, then open the saved copy.
  Check the native Settings menu and Windows click handling from #98 and #105. Earlier
  decisions are in [M6 UX](M6_UX.md#ui-다듬기2026-11-01).
- **Review accessibility.** Verify keyboard focus and spoken labels with Narrator and VoiceOver
  in the queue, editor, timeline and save confirmations. The Mac accessibility API exposed
  the privacy settings and accepted slider values. On Linux, check list changes with a
  screen reader on Wayland after the AT-SPI client reported cache and event warnings on Xvfb.
- **Linux D-Bus.** Recheck `cargo deny check` for RUSTSEC-2026-0724 before tagging.
  The [5.19.1 release](https://github.com/z-galaxy/zbus/releases/tag/zbus-5.19.1) includes
  the fix. The advisory database still reported only 6.9.0 and later at the last local check.
- **Comparison with 1.12.1.** Repeat the [photo benchmark](../CONTRIBUTING.md#benchmarks-and-additional-tests),
  measure speed and long runs, and check Windows DML on NVIDIA, Intel and AMD hardware.
  The video tracking replay matched the reference counts with tiles both on and off.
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
