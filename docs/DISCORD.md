# Discord status (Rich Presence)

Lantern can show what you're playing on your Discord profile, in the member list and
in your friends' activity, the same way Minecraft mods and many PC games do:

```
Playing Lantern
Pokémon FireRed · Nuzlocke (2 lost)
Wild battle: Spearow Lv 44 · Ruin Valley  (5 of 6)
⏱ 01:12:40 elapsed
[big picture: Lantern]  [small picture: your lead Pokémon]
```

It's **off until you turn it on**, and Lantern only ever talks to the Discord app on
your own computer. Nothing is sent anywhere by Lantern itself.

- [Setting it up](#setting-it-up) (once, about 3 minutes)
- [What each level shows](#what-each-level-shows)
- [Every field, exactly](#every-field-exactly)
- [Privacy](#privacy)
- [Troubleshooting](#troubleshooting)
- [How it works](#how-it-works) (for the curious and for developers)

---

## Setting it up

Discord only shows a status for a registered *application*: that's where the name
after "Playing" and the big picture come from. You make one yourself, for free. It
isn't a bot and needs no permissions.

### 1. Make the Discord application

1. Open <https://discord.com/developers/applications> and sign in with your Discord account.
2. Click **New Application**. Name it **Lantern** (or anything you like: Discord shows
   this name after "Playing"). Accept the terms and click **Create**.
3. On the **General Information** page, copy the **Application ID** (a long number,
   17 to 20 digits). This is not a secret; it's fine to share.

### 2. Add the big picture (optional, but nicer)

1. In the application, open **Rich Presence → Art Assets**.
2. Click **Add Image(s)** and upload a square PNG, at least 512×512. Lantern's own icon
   works well: `assets/icons/lantern-256.png` in this repository (or
   `assets/icons/lantern.png` for the large one).
3. Name the asset exactly **`lantern`** and click **Save Changes**.

New assets can take a few minutes (sometimes up to an hour) to appear on Discord.
Without this step the status still works, just without the big picture.

### 3. Tell Lantern

1. In Lantern: **Settings → Discord app ID**. Copy the Application ID, then pick
   **Paste ID from clipboard** (or **Type the ID**, then Enter).
2. **Settings → Discord status**: pick how much to show (see below).
3. Start a game. The status appears within a few seconds and disappears when you quit
   the game.

Discord itself must be running on the same computer (the app, not the website),
and **Settings → Activity Privacy → Share your detected activities with others** must
be on in Discord.

---

## What each level shows

| Settings → Discord status | Top line | Second line | Team |
|---|---|---|---|
| **Off** (default) | nothing is sent | | |
| **Game only** | the game | | |
| **Game, place and battles** | the game, Nuzlocke deaths | where you are, or the battle | |
| **Everything, team included** | the game, Nuzlocke deaths | where you are and your lead Pokémon, or the battle | team size, lead's picture, the whole team on hover |

All levels show how long you've been playing.

Examples at **Everything, team included**:

| Situation | Top line | Second line |
|---|---|---|
| Walking around | `Pokémon HeartGold` | `Route 29 · Cyndaquil Lv 7 (1 of 6)` |
| Nuzlocke, walking | `Pokémon FireRed · Nuzlocke (2 lost)` | `Ruin Valley · Charizard Lv 90 (5 of 6)` |
| Wild battle | `Pokémon Platinum · Nuzlocke` | `Wild battle: Bidoof Lv 2 · Route 201 (1 of 6)` |
| Trainer battle | `Pokémon FireRed` | `Trainer battle: Onix Lv 14 (2 left) · Pewter Gym (3 of 6)` |
| Run lost | `Pokémon Emerald · Nuzlocke (wiped out)` | … |

Hovering over the big picture shows the whole team, e.g.
`Pokémon FireRed · ★Charizard 90, Lapras 67, ☠Zapdos 68, Spearow 44`
(★ shiny, ☠ dead in your Nuzlocke run). Hovering over the small picture shows the
lead: `Charizard Lv 90 · 254/277 HP`.

### Which games show what

Your place, party and battles come from the same live reading as the route guide panel:

| Game | Place | Team | Battles |
|---|---|---|---|
| FireRed, LeafGreen, Emerald | ✓ | ✓ | ✓ |
| Ruby, Sapphire | ✓ | ✓ | |
| Platinum, HeartGold, SoulSilver (and DS hacks built on them) | ✓ | ✓ | ✓ |
| Black, White, Black 2, White 2 (and hacks) | ✓ | ✓ | |
| GBA hacks (Unbound…) | ✓ (once the hack's map table is found) | | |
| 3DS games | the place you picked in Pause → Route guide | | |
| Other GBA / DS games | | | |

Games with nothing to read still show the game and the time. PC fan games (Wine /
native) don't show a status yet.

---

## Every field, exactly

Discord's activity has a handful of fields; Lantern fills them like this. Text is cut
to Discord's 128-character limit with an ellipsis (…).

| Discord field | Lantern puts there | Levels |
|---|---|---|
| `details` (top line) | game title, plus ` · Nuzlocke`, ` (N lost)`, ` (wiped out)` or ` (ended)` while a run exists | all (Nuzlocke part from *place*) |
| `state` (second line) | battle: `Wild battle: <foe> Lv <n> · <place>` / `Trainer battle: <foe> Lv <n> (<k> left) · <place>`; otherwise `<place>`, plus ` · <lead> Lv <n>` at *full* | *place*, *full* |
| `party.size` | Pokémon still standing (not fainted, not dead in the run), out of 6: Discord shows `(5 of 6)` | *full* |
| `timestamps.start` | when you started the game | all |
| `assets.large_image` | the art asset named `lantern` | all |
| `assets.large_text` (hover) | game title; at *full* also every party Pokémon and level | all |
| `assets.small_image` | the lead Pokémon's sprite (shiny sprite for shinies) from PokeAPI's sprite collection: `https://raw.githubusercontent.com/PokeAPI/sprites/master/sprites/pokemon/<number>.png` | *full* |
| `assets.small_text` (hover) | lead's name, level and HP | *full* |

The "lead" is the first party Pokémon that's still standing.

The status updates when something it shows changes, at most once every 5 seconds
(Discord allows 5 updates per 20 seconds).

---

## Privacy

- **Off by default.** Nothing happens until you pick a level in Settings.
- **Local only.** Lantern connects to the Discord app on this computer through a local
  socket (Linux / macOS) or named pipe (Windows). It doesn't contact Discord's servers;
  the Discord app does that, as it does for any game.
- **What Discord gets** is exactly the fields in the table above: the game's title as
  written in your library, the place name, species names, levels and HP. Never your
  save, your ROM, your trainer name, nicknames, file names or folders.
- **Who sees it** is up to Discord's own settings: Discord → Settings → Activity
  Privacy (per server, too). Quitting the game clears the status, and with Lantern's
  setting at **Off** the next game sends nothing.
- **The small picture** is a link to a public sprite on GitHub; Discord's servers fetch
  it, not your computer. Only the species number is in the link.
- **The application ID** is stored in `~/.config/lantern/discord-app-id.txt`. It isn't a
  password: anyone can see an application ID, and it can't be used to act as you.
- **Streaming?** Use **Game only** to keep your route and team off your profile.

---

## Troubleshooting

Run Lantern from a terminal to see what the Discord part says (lines start with
`lantern: Discord status`). It says each problem once, then quietly retries every 20
seconds, so starting Discord after the game is fine.

| Message / symptom | What to do |
|---|---|
| `Discord status is on but no Discord app ID is set` | Settings → Discord app ID (step 3 above). |
| `Discord isn't running (no discord-ipc socket found)` | Start the Discord **app** (the browser version can't show game status). Flatpak and Snap Discord, Discord Canary and Vesktop are all found automatically. See also the sandbox note below. |
| `Discord refused the connection: Invalid Client ID` | The ID is wrong. Copy the **Application ID** (not the Public Key, not a bot token) again. |
| Status never appears, no error | In Discord: Settings → Activity Privacy → turn on *Share your detected activities with others*. Also check you didn't hide activity for that server. |
| No big picture | The art asset must be named exactly `lantern`; new assets take a while to show up. |
| No small Pokémon picture | Only at *Everything, team included*, and only once the game has loaded your save. |
| Place says something odd | The status shows what the route guide panel shows; if the panel is wrong, so is the status. |
| Status stays after quitting | Discord keeps the last status for a few seconds after a game disconnects; if it lingers, restart Discord. |

**Sandboxed Discord on Linux.** Lantern looks for the socket in `$XDG_RUNTIME_DIR`,
`$TMPDIR`, `$TMP`, `$TEMP` and `/tmp`, and in these subfolders of each:
`app/com.discordapp.Discord`, `app/com.discordapp.DiscordCanary`,
`app/dev.vencord.Vesktop`, `.flatpak/dev.vencord.Vesktop/xdg-run`, `snap.discord`,
`snap.discord-canary`. If yours lives elsewhere, link it:

```bash
ln -sf "/path/to/discord-ipc-0" "$XDG_RUNTIME_DIR/discord-ipc-0"
```

**Lantern itself in a Flatpak or Steam's runtime** needs to see that folder too (for
Flatpak: `--filesystem=xdg-run/discord-ipc-0`).

**Testing without the settings screen:** `LANTERN_DISCORD_APP_ID=<id> lantern` uses
that ID for one run.

---

## How it works

Code: [`src/discord.rs`](../src/discord.rs) (the connection and the status text),
`Session::update_presence` in [`src/main.rs`](../src/main.rs) (filling it from the game).

### The local protocol

The Discord desktop app listens for local programs on `discord-ipc-0` … `discord-ipc-9`
(a Unix socket on Linux and macOS, `\\.\pipe\discord-ipc-N` on Windows). Every message,
both ways, is a frame:

```
┌──────────────┬──────────────┬────────────────────────┐
│ opcode u32 LE│ length u32 LE│ JSON, `length` bytes    │
└──────────────┴──────────────┴────────────────────────┘
opcodes: 0 handshake · 1 frame · 2 close · 3 ping · 4 pong
```

1. Lantern sends a handshake: opcode 0, `{"v":1,"client_id":"<application id>"}`.
2. Discord answers opcode 1 with `{"cmd":"DISPATCH","evt":"READY",…}`, or opcode 2
   (close) with a reason such as an invalid client id.
3. To set the status Lantern sends opcode 1:
   ```json
   {"cmd":"SET_ACTIVITY","nonce":"7",
    "args":{"pid":12345,"activity":{"details":"…","state":"…","party":{…},"assets":{…},"timestamps":{…}}}}
   ```
   Discord answers with the same `nonce` (or `"evt":"ERROR"` and a message). Lantern
   answers pings (opcode 3) with pongs (opcode 4).
4. `"activity": null` clears the status; so does closing the connection. Lantern sends
   the clear when the game ends.

### Threads and timing

```
game loop (main thread)                     discord thread
──────────────────────                      ──────────────
every ~0.4 s: read battle  ─┐
every 2 s: build Info ──────┴─ Presence::set ──► channel ──► keep the newest status
                                                              │ changed? ≥ 5 s since last send?
                                                              ▼
                                                   connect (retry every 20 s)
                                                   SET_ACTIVITY, wait for its reply
Session dropped (game quit) ── channel closes ──► clear status, close socket, thread ends
```

The game loop never waits on Discord: a slow or missing Discord only affects the
background thread.

### Adding to the status

`discord::activity(&Info) -> serde_json::Value` is a pure function: add a field to
`Info`, fill it in `update_presence`, use it in `activity`, and add a case to the tests
in `src/discord.rs`. Keep within Discord's limits: 128 characters per text field, 2
buttons at most, images either an art-asset name or an `https` link.

### Tests

```bash
cargo test discord
```

- `levels`, `battles`, `limits_and_ids`: what each level shows, length limits, ID checks.
- `talks_to_discord`: a pretend Discord on a local socket checks the handshake and the
  `SET_ACTIVITY` frame byte for byte.

To watch the real thing without a Discord account, run a pretend Discord that prints
what it gets (Linux):

```python
# fake_discord.py: python3 fake_discord.py /run/user/1000/lantern-test/discord-ipc-0
import socket, struct, json, sys, os
path = sys.argv[1]
os.makedirs(os.path.dirname(path), exist_ok=True)
if os.path.exists(path): os.remove(path)
srv = socket.socket(socket.AF_UNIX); srv.bind(path); srv.listen(1)
c, _ = srv.accept()
def rd():
    h = c.recv(8, socket.MSG_WAITALL); op, n = struct.unpack('<II', h)
    return op, json.loads(c.recv(n, socket.MSG_WAITALL))
def wr(op, v):
    d = json.dumps(v).encode(); c.sendall(struct.pack('<II', op, len(d)) + d)
print(rd()); wr(1, {'cmd': 'DISPATCH', 'evt': 'READY', 'data': {}})
while True:
    op, m = rd(); print(json.dumps(m['args']['activity'], ensure_ascii=False))
    wr(1, {'cmd': 'SET_ACTIVITY', 'nonce': m['nonce'], 'data': {}})
```

then start Lantern with `TMPDIR` pointing at that folder and any 17–20 digit ID:

```bash
TMPDIR=/run/user/1000/lantern-test LANTERN_DISCORD_APP_ID=1234567890123456789 lantern
```

(Use `TMPDIR`, not `XDG_RUNTIME_DIR`: changing the latter also hides your sound server
from Lantern.)
