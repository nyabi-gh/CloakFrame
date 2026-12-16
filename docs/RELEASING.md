# Releasing CloakFrame

Maintainer notes for publishing CloakFrame 2. Contributors do not need any of this; see
[CONTRIBUTING.md](../CONTRIBUTING.md) to build and test.

CloakFrame 2 has no stable release yet. M7 of the [plan](RUST_PORT_PLAN.md) (8, 10) builds
the installers, signing and the update feed; so far the releases are previews for macOS,
Windows and, from 2.0.0-preview.4, Linux. The `release.yml` workflow that released 1.12.1 and earlier, with the CMake build
and the deleted `CloakFrame-updates` repository, is kept at the `v1.12.1` tag, and its notes
are in this file's history: `git show 78bff36:docs/RELEASING.md`.

## Preview

The [release workflow](../.github/workflows/release.yml) builds three packages, each with the
ffmpeg and ffprobe that `native.toml` pins (see [FFmpeg builds](#ffmpeg-builds)):

- The macOS arm64 app in a zip ([macos_preview.sh](../tools/package/macos_preview.sh)),
  ad-hoc signed and not notarized.
- The Windows x64 Velopack installer ([windows.ps1](../tools/package/windows.ps1)). It is not
  Authenticode signed (decision 2026-10-30, no budget), so SmartScreen warns on its first
  run. The portable zip vpk also writes is not released.
- The Linux x86_64 AppImage ([linux.sh](../tools/package/linux.sh)), which is Velopack's package
  on Linux. Built on Ubuntu 24.04, so it runs where glibc is 2.39 or newer
  ([M7_LINUX](M7_LINUX.md)).

On a pull request that changes the packaging, and when run by hand, the workflow only builds
them, installs, opens and uninstalls the Windows app, running its ffmpeg and ffprobe, and opens
the AppImage, there and on four other distributions. On a
`v*` tag it also signs the update packages and drafts the pre-release. Publishing the draft
publishes the update feed.

1. Set the workspace version in `Cargo.toml` to the preview version, such as
   `2.0.0-preview.1`. The macOS bundle versions take its numbers only (`2.0.0`).
2. Review [PREVIEW_NOTES.md](PREVIEW_NOTES.md) against the previous tag. It becomes the release
   description. Keep its links absolute. Check the platform requirements, upgrade paths,
   FFmpeg source filename and [unreleased changes](../CHANGELOG.md#unreleased).
   Confirm that the [English](../README.md) and [Korean](USAGE.ko.md) guides show the build
   being tagged. Update [the screenshots](../CONTRIBUTING.md#desktop-ui-and-screenshots)
   when the controls change.
3. Tag the commit on `main` and push the tag. The `release` environment deploys only from
   `v*` tags, so the tag comes before the workflow, which checks that it matches the version:

   ```bash
   git tag v2.0.0-preview.1 origin/main
   git push origin v2.0.0-preview.1
   ```

4. The workflow signs the update packages and drafts the pre-release with the zip, the
   installer, the AppImage and the corresponding source of their FFmpeg, under the name it has on its
   FFmpeg pre-release. The draft also includes the tagged `manifests/native.toml` and one
   CycloneDX 1.5 JSON inventory per platform. Each covers the app's locked normal and build
   dependencies with release features, bundled native inputs and codecs compiled from source.
   Native hashes refer to the original downloads. The inventory excludes optional downloads,
   packaging tools and the planned Sparkle integration. To reproduce it after a Windows build,
   run `python -I tools/package/sbom.py windows-x64 target` from the repository root.
5. Before publishing, download the draft assets and compare `native.toml` with the tagged
   file. Check the version and platform in each `CloakFrame-<version>-<platform>.cdx.json`
   and confirm the corresponding FFmpeg source is present. Open each package as described
   in the release notes. Verify the icon in the launcher and the workspace (ICNS for macOS,
   ICO for Windows, 512 px PNG for Linux). Add a public sample, approve it and open the saved
   copy. Resume a pending review after restarting. Publish the draft after these checks.
6. Publishing starts [publish-feed.yml](../.github/workflows/publish-feed.yml). It takes the
   signed packages from the tag's release run, uploads the release's FFmpeg source, the packages
   and their `.sig` to the `updates` pre-release, and then `releases.win.json` and
   `releases.linux.json`, which installed apps read
   ([M7_UPDATES](M7_UPDATES.md)). Every version goes to the one channel of its platform, `win`
   or `linux`, so an installed preview updates to the next one. If it fails, re-run it from the Actions tab.

The README links to the full releases page for previews. The stable badge uses
`/releases/latest` and continues to point to 1.x until a stable 2.x release is published.

## FFmpeg builds

The packages bundle an ffmpeg and ffprobe that [tools/ffmpeg](../tools/ffmpeg) builds
from the sources `manifests/native.toml` pins (`use = "source"`), with only what the engine
uses ([M7_FFMPEG](M7_FFMPEG.md)). The builds are published once per FFmpeg build, not with
every app release, as a pre-release named `ffmpeg-<FFmpeg version>-<revision>` that holds a
`.tar.xz` per platform, the corresponding source and `SHA256SUMS.txt`.
[ffmpeg.yml](../.github/workflows/ffmpeg.yml) builds, checks and tests them on every pull
request that changes the build. Its source job alone downloads the sources and bundles them,
taking those of the published build from its corresponding source and only new ones from
upstream; the build jobs work offline from that bundle, so what is published is built from the
source published beside it. If upstream resets the source job's download of a new source,
re-run that job.

1. Change the pinned sources or `tools/ffmpeg`. For a new build of the same FFmpeg version,
   raise the number in `tools/ffmpeg/revision`; for a new FFmpeg version, set it back to 1.
2. Merge it with a green `ffmpeg.yml`, then tag that commit on `main` and push the tag. The
   publish job checks that the tag matches the version and revision:

   ```bash
   git tag ffmpeg-9.0.2-1 origin/main
   git push origin ffmpeg-9.0.2-1
   ```

3. Pin the published archives in `native.toml`: each platform's `ffmpeg` (`use = "bundle"`)
   and the source archive, `ffmpeg-corresponding-source` (`use = "attach"`). The
   third-party builds under `test-ffmpeg` stay; the tests make their inputs with them.

FFmpeg built this way is GPL-2.0-or-later. Every app release that carries it also carries the
source archive from that pre-release, and so does the `updates` release, which serves the
update packages (plan 10.1).

## Signing keys

CloakFrame 2 does not update from 1.x (plan 0.1), so it does not trust the 1.x update
keys. M7 creates a new Sparkle key for macOS and a new update key for Windows and Linux,
and 2.0 pins only those (decision 2026-10-29). The 1.x keys were repository secrets that a
workflow on any branch could read, and no 1.x release follows 1.12.1, so they are retired.

- The eight repository secrets the 1.x release used (`CLOAKFRAME_UPDATE_PRIVATE_KEY`,
  `SPARKLE_ED_PRIVATE_KEY`, `MACOS_CERTIFICATE_P12`, `MACOS_CERTIFICATE_PASSWORD`,
  `APPLE_DEVELOPER_ID`, `MACOS_NOTARY_KEY`, `MACOS_NOTARY_KEY_ID` and
  `MACOS_NOTARY_ISSUER_ID`) and the repository variables `CLOAKFRAME_UPDATE_PUBLIC_KEY`
  and `SPARKLE_ED_PUBLIC_KEY` were deleted on 2026-10-30. M7 sets the Apple certificate and
  a notary key again, in the `release` environment, where the release workflow needs them.
- Create each new key pair on a machine that is not a CI runner, keep an offline copy,
  and delete the exported private key from that machine. Losing a private key means
  installed clients reject every later update, so it has to outlive the machine that
  created it.
- The Velopack update key is an Ed25519 pair. The private half, in PEM, is the
  `CLOAKFRAME2_UPDATE_PRIVATE_KEY` secret; the public half, the base64 of its 32 bytes, is
  the `CLOAKFRAME2_UPDATE_PUBLIC_KEY` variable, which every Windows and Linux release build
  needs ([M7_UPDATES](M7_UPDATES.md)).
  [sign_updates.py](../tools/package/sign_updates.py) signs the full packages a feed lists.
- Store every signing secret in the `release` environment, never in the repository.
  Environment protection, which limits deployments to `v*` tags, applies only to
  environment secrets; a repository secret can be read by a workflow pushed to any
  branch. Only the signing job declares `environment: release`; the build jobs, which run
  third-party tools, reference no secret. Public keys are not secret and are repository variables.

The Velopack update key pair, and the public half for the variable:

```bash
openssl genpkey -algorithm ed25519 -out update-key.pem
openssl pkey -in update-key.pem -pubout -outform DER | tail -c 32 | base64
```

```bash
gh secret list --env release
gh secret list   # must list none of the signing secrets
```
