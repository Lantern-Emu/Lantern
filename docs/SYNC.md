# Google Drive save sync

Keep GBA / GB / GBC / DS battery saves (every save profile) the same on every computer and Steam Deck.

## Use it

| Step | Where |
|---|---|
| Sync one game | Game menu → Misc. → Sync saves (Google Drive) → Sync this game's saves now |
| Sync every game | … → Sync every game's saves |
| First time on a device | … → Link Google Drive and sync this game… shows a code: tap / click **Open google.com/device** (opens the browser and copies the code), or open it on a phone; enter the code, allow. Lantern carries on by itself |
| Stop syncing on a device | … → Unlink Google Drive on this device (saves stay on Drive) |
| From Settings | Settings → Google Drive saves: Link Google Drive, Link and sync all games, Sync all games now, Unlink this device; shows the linked account |

- **Use a new Google account made just for Lantern saves.** Lantern asks only for `drive.file` (files it made itself), but a separate account keeps your main one out of it entirely.
- Saves go in **Lantern Saves** on that Drive, in a folder per game (named after its title); saves left loose by v0.1.2 and older move into their game's folder at the next sync. Link the same account on each device.
- Newest wins, per save file: only on one side → copied over; on both → the newer replaces the older.
- A local save about to be replaced is backed up first (`bank/backups/<game>`). Drive also keeps its own file history.
- Saves match by ROM file name (`Emerald.gba` ↔ `Emerald.srm`); when the ROM is named differently, by game title, Drive folder name or the save's own file name (case, accents, "Pokémon", "Version" and `(USA)`-style tags ignored), then, for official games, by the game the ROM is (saves synced by this release on).
- Pick any synced save by hand: Saves → **Import a save from Google Drive…** (lists every game's saves; the one you pick becomes a new profile of the game you choose).
- A save you uploaded on drive.google.com is invisible to Lantern (`drive.file`). Share it as **Anyone with the link**, copy the link, then Saves → **Import a save from a Google Drive link…** → Paste.
- Sync before you put a device down and after you pick another up; it isn't automatic.
- Save states aren't synced (they depend on the core build).

## The Google API client (once, by whoever builds Lantern)

Google needs an OAuth client for any app that talks to Drive. Release builds include one when the
`LANTERN_GDRIVE_CLIENT_ID` / `LANTERN_GDRIVE_CLIENT_SECRET` repository variables are set. To make one:

1. [console.cloud.google.com](https://console.cloud.google.com) → new project → **APIs & Services → Library → Google Drive API → Enable**.
2. **OAuth consent screen** (Google Auth Platform): External; app name Lantern; scope `.../auth/drive.file`. While in Testing, add each Google account that will sync under **Test users** (or Publish the app; `drive.file` needs no verification).
3. **Credentials → Create credentials → OAuth client ID → TVs and Limited Input devices**. Copy the client ID and secret (a device-flow secret isn't secret; it ships in the app).
4. Give them to Lantern, any one of:
   - build time: `LANTERN_GDRIVE_CLIENT_ID=… LANTERN_GDRIVE_CLIENT_SECRET=… cargo build --release`
   - run time: the same environment variables
   - `gdrive.toml` in the config folder: `client_id = "…"` and `client_secret = "…"`

Every device must use the **same** client: `drive.file` only shows a client the files that client made.

## Files

| File | What |
|---|---|
| `<config>/gdrive.toml` | client (optional), the sign-in token, the linked address (mode 600 on Linux / macOS) |
| Drive: `Lantern Saves/<game title>/<rom>.srm`, `<rom>@<profile>.srm` | the synced saves |
