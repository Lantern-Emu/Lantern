# Releasing Lantern

Pushing a `v*` tag makes GitHub Actions (`.github/workflows/release.yml`) build and
publish:

| Platform | File | Update format |
|---|---|---|
| Windows x64 | `lantern_<ver>_x64-setup.exe` (installs per user, no admin) | `nsis` |
| macOS Apple Silicon | `Lantern.dmg`, `Lantern.app.tar.gz` | `app` |
| Linux x64 / Steam Deck | `lantern_<ver>_*.AppImage` (built on Ubuntu 22.04) | `appimage` |

plus `latest.json`, which the in-app updater reads.

Lantern never updates by itself. Settings → **Check for updates** asks GitHub for
`latest.json`; if there's a newer version the button becomes **Update now**, and
after it installs, **Restart to finish updating**. An update is installed only if
its signature matches the public key built into the app.

## One-time setup

1. Make the update-signing key pair (keep the private key and password safe; losing
   it means existing installs can't verify future updates):

   ```sh
   cargo install cargo-packager --locked
   cargo packager signer generate -w ~/.lantern-update.key
   ```

2. In the GitHub repo, Settings → Secrets and variables → Actions:
   - **Variable** `LANTERN_UPDATE_PUBKEY`: the contents of `~/.lantern-update.key.pub`
   - **Secret** `LANTERN_UPDATE_PRIVATE_KEY`: the contents of `~/.lantern-update.key`
   - **Secret** `LANTERN_UPDATE_PRIVATE_KEY_PASSWORD`: its password

3. The repo must be public: the updater downloads releases without logging in.

## Each release

1. Bump `version` in `Cargo.toml` (the updater only offers newer versions) and commit.
2. Tag and push: `git tag v0.2.0 && git push origin v0.2.0`.

To try the build without publishing, run the workflow from the Actions tab with
"Publish a GitHub release" unticked; the installers are attached to the run.

## Build quirks (fixed in the workflow)

| Symptom in the Actions log | Cause | Fix in `release.yml` |
|---|---|---|
| `Compatibility with CMake < 3.5 has been removed` (sdl2-sys, Windows / macOS) | CMake 4 on the runners vs SDL2's old minimum | job env `CMAKE_POLICY_VERSION_MINIMUM: "3.5"` |
| `appimagetool: found 1 ERROR(S)` … `AppRun` (Linux) | cargo-packager saves its AppImage tools as mode 764; the current plugin wants AppRun runnable by all | step "Get the AppImage tools, executable" downloads them first with mode 755 |
| `HTTP Error 403: rate limit exceeded` in `fetch_cores.py` | anonymous GitHub API calls from shared runner IPs | the step passes `GITHUB_TOKEN`; the script retries 403 / 429 / 5xx |
| macOS: app "is damaged and can't be opened" | no code signature at all (Apple Silicon) | ad-hoc signing in Cargo.toml; the "Check the Mac app's signature" step verifies it |
| macOS build "cancelled" after ~15 min with no steps run; `release` skipped | no macOS arm64 runner free in time (annotation: "capacity constraints") | not a code problem: `gh run rerun <id> --failed` builds only the Mac job and then publishes |
| Re-pushing a moved tag starts no run | GitHub ignores force-pushed tags | Actions → Release → Run workflow, pick the tag, tick "Publish", or `gh workflow run release.yml --ref v0.1.0 -f publish=true` |
| `release already exists` (release made by hand on GitHub first) | `gh release create` refuses an existing release | the publish step uploads to the existing release instead (`--clobber`); re-run from `main` with "Publish" |
| `HTTP 403: Resource not accessible by integration` in "Publish the release" (and `"workflow" scope may be required` from `gh release create` locally) | `--target <sha>` makes GitHub check the tag's workflow files; if they differ from `main`'s (re-running an old tag, or `release.yml` changed on `main` while the release was building) the Actions token isn't allowed. A new tag on the current `main`, with no workflow change pushed during the run, publishes fine | not fixed in the workflow yet (pushing workflow changes needs a token with the `workflow` scope): drop `--target "$GITHUB_SHA"` when the tag exists. Meanwhile publish by hand: run the workflow with "Publish" unticked, `gh run download <id>`, `python .github/scripts/make_manifest.py <ver> Lantern-Emu/Lantern dist dist/latest.json`, `gh release create vX.Y.Z dist/* --title "Lantern X.Y.Z" --generate-notes --verify-tag` |

## Not covered yet

- Windows code signing: without a certificate, SmartScreen warns about an unknown
  publisher.
- macOS notarization: the app is only ad-hoc signed (`signing-identity = "-"` in
  Cargo.toml, entitlements in `assets/macos/entitlements.plist`), so Gatekeeper blocks
  the first launch until it's allowed in System Settings → Privacy & Security. An
  unsigned app (v0.1.0) is reported as "damaged" instead, with no Open Anyway button.
- Intel Macs and ARM Linux builds.
