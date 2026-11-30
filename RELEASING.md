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

## Not covered yet

- Windows code signing: without a certificate, SmartScreen warns about an unknown
  publisher.
- macOS signing and notarization: without an Apple Developer account, Gatekeeper
  blocks the app until it's allowed in System Settings → Privacy & Security.
- Intel Macs and ARM Linux builds.
