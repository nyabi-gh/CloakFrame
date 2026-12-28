# Releasing CloakFrame

Use this guide to publish CloakFrame 2 from `main`. For a development build, see
[CONTRIBUTING.md](../CONTRIBUTING.md). The 1.x release process is archived at `v1.12.1`.

## Release process

The [release workflow](../.github/workflows/release.yml) builds three packages. Only a
matching `v*` tag signs the Windows and Linux update packages and creates a draft.
A manual run on `main` exercises packaging without access to the signing key.

- [Windows x64](../tools/package/windows.ps1) uses Velopack Setup. The workflow installs,
  opens and uninstalls it and runs the bundled ffmpeg and ffprobe. There is no Authenticode
  signature, so document the possible SmartScreen warning. Omit the portable ZIP.
- [Linux x86_64](../tools/package/linux.sh) uses a Velopack AppImage built on Ubuntu 24.04
  with glibc 2.39. The workflow checks the window and startup on
  [several distributions](M7_LINUX.md).
- [macOS arm64](../tools/package/macos_bundle.sh) requires Apple silicon and macOS 15.
  Actions produces an ad-hoc signed ZIP. For a stable version this ZIP stays in Actions.
  The public download is a Developer ID signed and notarized DMG. Mac updates are manual.

### Check a build without publishing

Merge the reviewed changes, check the resulting commit on `main` and run **Release**
manually on that branch. Compare the run's commit with `git rev-parse origin/main`.
Inspect the packages, window captures and inventories in the run's artifacts.
The tag-only signing and draft jobs stay skipped. The public downloads and `updates`
feeds stay at their last published versions.

### Verify review and export

Repeat the [mixed photo and video check](M8_REVIEW.ko.md) for each candidate package.
Use public samples in a temporary folder. Record the build, OS, display scale and any steps
you could not run.

1. Prepare one photo with an existing output of the same name, two other files eligible
   for approval (including a video with audio) and one extra file. At 860×580, add the
   folder, remove the extra file and open Output from the audio notice. Enable audio
   removal, return to the same batch, start analysis and quit after it finishes.
2. Resume the review. Confirm that **Approve Ready** saves the two eligible files and
   skips the conflict. Approve the photo separately with the suggested name and verify
   that the original and existing output are unchanged.
3. Select the saved item, check the path with **Show in Folder** and use **Open**.
   Compare the copy with the original and check focus after Escape. Play the full output
   video and verify the audio setting. Check list updates and labels with a screen reader.

### Prepare and tag

1. Set the workspace version in `Cargo.toml`. Check both the workspace and fuzz lockfiles.
   Review the [changelog](../CHANGELOG.md), [English](../README.md) and
   [Korean](USAGE.ko.md) guides, [screenshots](../CONTRIBUTING.md#desktop-ui-and-screenshots)
   and [release notes](RELEASE_NOTES.md). The draft job uses that file verbatim. Update
   the planned-package wording and the changelog's release status. Pin guide links to
   the release tag, and link each package, checksum list and FFmpeg source archive with
   absolute GitHub URLs. Match the file names and requirements to the build.
2. Merge the reviewed changes into `main`. Check CI, including `cargo deny check`, and the packaging run. Confirm the commit,
   the version and that the tag is unused. Create a single tag on that exact commit.
   For example, for 2.0.0, after fetching and verifying `origin/main`:

   ```bash
   git tag v2.0.0 origin/main
   git push origin refs/tags/v2.0.0
   ```

3. Check the **Release** run for the tag, including **Sign the update packages** and the draft.
   The stable draft starts with Setup, AppImage, the [FFmpeg source](#ffmpeg-builds),
   `native.toml` and three CycloneDX 1.5 inventories. Leave it unpublished during validation.

### Sign the Mac build

On the signing Mac, use a clean checkout of the tag, Python 3.11+, Xcode tools, a
Developer ID Application identity in Keychain and `asc` authenticated for the same team.
With more than one identity, set `DEVELOPER_ID_APPLICATION` to the certificate fingerprint.
Set `run` to the successful tag run ID and use a new work directory.

```bash
tag=v2.0.0
work=$(mktemp -d)
gh run download "$run" -n macos -D "$work/mac"
gh release download "$tag" -D "$work/dist"
tools/package/macos_release.sh "$work/mac/CloakFrame-${tag#v}-macOS-arm64.zip" "$work/dist"
```

[macos_release.sh](../tools/package/macos_release.sh) checks the bundle identity, version,
architecture and icon. It signs the runtime, FFmpeg tools and app with hardened runtime,
notarizes and staples the app, then signs, notarizes and staples the DMG. Check Gatekeeper
and the stapled ticket again on a copy from the mounted image. Confirm the Applications
link, launch the app, and keep the signed file unchanged for upload.

### Verify and publish

1. Compare `native.toml` with the tag and the FFmpeg archive hash with its manifest pin.
   Inspect each `CloakFrame-<version>-<platform>.cdx.json` for app version, target, components
   and native inputs. To reproduce the inventories, follow the
   [platform checks](../manifests/README.md#플랫폼별-빌드-구성-목록). Native hashes identify source
   downloads. Optional downloads and packaging tools are outside these inventories.
2. Check both `windows-feed-signed` and `linux-feed-signed` artifacts against the
   [pinned update key](#signing-keys), including versions, filenames and package hashes.
   Check startup, the icon and bundled tools on each available platform. With a public
   sample, check review, export, reopening and session recovery. Record the environments
   actually tested and any remaining hardware or upgrade checks in [M7_RELEASE](M7_RELEASE.md).
3. Confirm there are eight files in `dist`, including the DMG. Generate checksums once in
   the clean directory, then upload only the two missing files. Verify the draft body,
   tag, nine assets and digests. Publish when the release is approved.

   ```bash
   (cd "$work/dist" && LC_ALL=C shasum -a 256 * > SHA256SUMS.txt)
   gh release upload "$tag" "$work/dist/CloakFrame-${tag#v}-macOS-arm64.dmg" "$work/dist/SHA256SUMS.txt"
   gh release view "$tag" --json isDraft,isPrerelease,tagName,assets,body
   gh release edit "$tag" --draft=false --prerelease=false --latest
   ```

4. Publishing starts [publish-feed.yml](../.github/workflows/publish-feed.yml). It finds
   the successful release run for the same tag and commit, checks each full package, then
   uploads the source, packages and signatures to `updates` before replacing
   `releases.win.json` and `releases.linux.json`. Check the run, public feeds, signatures,
   downloads, checksums and GitHub's latest release. Refresh the download links in
   both guides and the [documentation index](README.md), then record the published
   version and verification results in [M7_RELEASE](M7_RELEASE.md).
   If an upload fails, inspect the error
   and re-run the failed job. See [M7_UPDATES](M7_UPDATES.md) for the client checks.

### Previews

Use a version such as `2.1.0-preview.1` and replace the [preview notes](PREVIEW_NOTES.md)
for that version. The draft is a pre-release and includes the ad-hoc signed **CloakFrame
Preview** ZIP. Keep it marked as a pre-release. Publishing it leaves the stable feed and
latest release unchanged. Earlier 2.0 previews share the feed and can update to 2.0.0
on Windows and Linux once it is published.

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
keys. Windows and Linux pin the new Velopack update key. The Mac app has no Sparkle feed. The 1.x keys were repository secrets that a
workflow on any branch could read, and no 1.x release follows 1.12.1, so they are retired.

- The eight repository secrets the 1.x release used (`CLOAKFRAME_UPDATE_PRIVATE_KEY`,
  `SPARKLE_ED_PRIVATE_KEY`, `MACOS_CERTIFICATE_P12`, `MACOS_CERTIFICATE_PASSWORD`,
  `APPLE_DEVELOPER_ID`, `MACOS_NOTARY_KEY`, `MACOS_NOTARY_KEY_ID` and
  `MACOS_NOTARY_ISSUER_ID`) and the repository variables `CLOAKFRAME_UPDATE_PUBLIC_KEY`
  and `SPARKLE_ED_PUBLIC_KEY` were deleted on 2026-10-30. Keep Developer ID and
  notarization credentials on the signing Mac.
- Create each new key pair on a machine that is not a CI runner, keep an offline copy,
  and delete the exported private key from that machine. Losing a private key means
  installed clients reject every later update, so it has to outlive the machine that
  created it.
- The Velopack update key is an Ed25519 pair. The private half, in PEM, is the
  `CLOAKFRAME2_UPDATE_PRIVATE_KEY` secret; the public half, the base64 of its 32 bytes, is
  the `CLOAKFRAME2_UPDATE_PUBLIC_KEY` variable, which every Windows and Linux release build
  needs ([M7_UPDATES](M7_UPDATES.md)).
  [sign_updates.py](../tools/package/sign_updates.py) signs the full packages a feed lists.
- Store the CI signing key in the `release` environment, never as a repository secret.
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
