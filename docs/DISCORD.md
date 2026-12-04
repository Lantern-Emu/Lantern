# Discord status (Rich Presence)

Lantern can show what you're playing on your Discord profile, like Minecraft mods do:

```
Playing Lantern
Pokémon FireRed · Nuzlocke (2 lost)
Wild battle: Spearow Lv 44 · Ruin Valley  (5 of 6)
⏱ 01:12:40 elapsed
[big picture: Lantern]  [small picture: your lead Pokémon]
```

It's **off by default**, and Lantern only talks to the Discord app on your own computer.

## Setting it up (once, ~3 minutes)

Discord shows a status only for a registered *application*. You make one for free; it
isn't a bot and needs no permissions.

1. **Make the application.** At <https://discord.com/developers/applications>, click
   **New Application**, name it **Lantern** (shown after "Playing") and create it. Copy
   the **Application ID** (17–20 digits; not a secret).
2. **Add the big picture (optional).** In **Rich Presence → Art Assets**, upload a square
   PNG of at least 512×512 (e.g. `assets/icons/lantern.png`), name it exactly
   **`lantern`** and save. New assets can take up to an hour to show.
3. **Tell Lantern.** **Settings → Discord app ID** → **Paste ID from clipboard** (or
   **Type the ID**). Then **Settings → Discord status** → pick a level. Start a game:
   the status appears within seconds and clears when you quit.

Discord must be running as the desktop app (not the website), with **Settings →
Activity Privacy → Share your detected activities with others** on.

## What each level shows

| Settings → Discord status | Top line | Second line | Extras |
|---|---|---|---|
| **Off** (default) | nothing is sent | | |
| **Game only** | game | | |
| **Game, place and battles** | game, Nuzlocke deaths | place, or the battle | |
| **Everything, team included** | game, Nuzlocke deaths | place and lead Pokémon, or the battle | team size, lead's picture, whole team on hover |

Every level shows time played. Examples at **Everything**:

| Situation | Top line | Second line |
|---|---|---|
| Walking | `Pokémon HeartGold` | `Route 29 · Cyndaquil Lv 7 (1 of 6)` |
| Nuzlocke | `Pokémon FireRed · Nuzlocke (2 lost)` | `Ruin Valley · Charizard Lv 90 (5 of 6)` |
| Trainer battle | `Pokémon FireRed` | `Trainer battle: Onix Lv 14 (2 left) · Pewter Gym (3 of 6)` |
| Run lost | `Pokémon Emerald · Nuzlocke (wiped out)` | … |

Hovering the big picture shows the team (`★Charizard 90, Lapras 67, ☠Zapdos 68…`;
★ shiny, ☠ dead in the run); the small picture shows the lead's name, level and HP.

| Game | Place | Team | Battles |
|---|---|---|---|
| FireRed, LeafGreen, Emerald | ✓ | ✓ | ✓ |
| Ruby, Sapphire | ✓ | ✓ | |
| Platinum, HeartGold, SoulSilver (and hacks) | ✓ | ✓ | ✓ |
| Black, White, Black 2, White 2 (and hacks) | ✓ | ✓ | ✓ |
| GBA hacks (Unbound…) | ✓ once its map table is found | | |
| 3DS games | the place picked in Pause → Route guide | ✓ | ✓ |

Other games show the game and time. PC fan games show no status yet.

## Privacy

- **Local only.** Lantern connects to the Discord app through a local socket (Linux /
  macOS) or named pipe (Windows); the Discord app talks to Discord, as for any game.
- **What's sent**: the game's title in your library, place, species names, levels and HP.
  Never your save, ROM, trainer name, nicknames, file names or folders.
- **The small picture** is a public PokeAPI sprite link on GitHub, fetched by Discord's
  servers; only the species number is in it.
- **Who sees it** is set in Discord → Activity Privacy (per server too). Streaming? Use
  **Game only** to keep your route and team private.
- The app ID is kept in `~/.config/lantern/discord-app-id.txt`; it can't be used to act as you.

## Troubleshooting

Run Lantern from a terminal: lines start with `lantern: Discord status`. Each problem is
said once, then retried every 20 s, so starting Discord later is fine.

| Message / symptom | Fix |
|---|---|
| `…no Discord app ID is set` | Settings → Discord app ID |
| `Discord isn't running (no discord-ipc socket found)` | Start the Discord app. Flatpak, Snap, Canary and Vesktop are found automatically; see below for others |
| `…Invalid Client ID` | Copy the **Application ID** again (not the Public Key or a bot token) |
| No status, no error | Turn on activity sharing in Discord (and for that server) |
| No big picture | The asset must be named `lantern`; new ones take a while |
| No small picture | Only at *Everything*, once the game has loaded your save |
| Wrong place | The status shows what the route guide panel shows |
| Status lingers after quitting | Discord keeps it a few seconds; restart Discord if it stays |

**Socket elsewhere?** Lantern looks in `$XDG_RUNTIME_DIR`, `$TMPDIR`, `$TMP`, `$TEMP`
and `/tmp`, and their `app/com.discordapp.Discord`, `app/com.discordapp.DiscordCanary`,
`app/dev.vencord.Vesktop`, `.flatpak/dev.vencord.Vesktop/xdg-run`, `snap.discord` and
`snap.discord-canary` subfolders. Otherwise link it:

```bash
ln -sf "/path/to/discord-ipc-0" "$XDG_RUNTIME_DIR/discord-ipc-0"
```

Lantern in a Flatpak needs `--filesystem=xdg-run/discord-ipc-0`.
`LANTERN_DISCORD_APP_ID=<id> lantern` uses an ID for one run.

---

## For developers

Code: [`src/discord.rs`](../src/discord.rs) (connection and status text),
`Session::update_presence` in [`src/main.rs`](../src/main.rs) (filling it from the game).

### Fields

Text is cut to Discord's 128 characters with "…". The lead is the first party Pokémon
still standing.

| Field | Contents | Levels |
|---|---|---|
| `details` | title, plus ` · Nuzlocke` and ` (N lost)` / ` (wiped out)` / ` (ended)` | all (Nuzlocke from *place*) |
| `state` | `Wild battle: <foe> Lv <n> · <place>`, `Trainer battle: <foe> Lv <n> (<k> left) · <place>`, or `<place>` (+ ` · <lead> Lv <n>` at *full*) | *place*, *full* |
| `party.size` | Pokémon standing, of 6 | *full* |
| `timestamps.start` | when the game started | all |
| `assets.large_image` / `large_text` | asset `lantern` / title (+ team at *full*) | all |
| `assets.small_image` / `small_text` | `https://raw.githubusercontent.com/PokeAPI/sprites/master/sprites/pokemon/<n>.png` (shiny for shinies) / lead's name, level, HP | *full* |

### Protocol

Discord listens on `discord-ipc-0` … `9` (Unix socket; `\\.\pipe\discord-ipc-N` on
Windows). Each frame is `opcode u32 LE · length u32 LE · JSON` (0 handshake, 1 frame,
2 close, 3 ping, 4 pong).

1. Handshake: opcode 0, `{"v":1,"client_id":"<id>"}`. Discord replies `READY` (opcode 1)
   or closes (opcode 2) with a reason.
2. Status: opcode 1, `{"cmd":"SET_ACTIVITY","nonce":"7","args":{"pid":…,"activity":{…}}}`;
   Discord replies with the same nonce or `"evt":"ERROR"`. Pings get pongs.
3. `"activity": null` or closing clears it; Lantern clears when the game ends.

### Threads and timing

The game loop reads battles every ~0.4 s and builds the status every 2 s, sending it to a
background thread over a channel. That thread keeps only the newest, sends it when it
changed and ≥ 5 s have passed (Discord allows 5 per 20 s), reconnects every 20 s, and
clears and exits when the game's session ends. The game loop never waits on Discord.

### Adding to the status

`discord::activity(&Info) -> serde_json::Value` is pure: add a field to `Info`, fill it
in `update_presence`, use it in `activity`, add a test case. Limits: 128 characters per
text field, 2 buttons, images as an asset name or `https` link.

### Tests

`cargo test discord`: `levels`, `battles`, `limits_and_ids`, and `talks_to_discord`
(a pretend Discord on a local socket checks the handshake and `SET_ACTIVITY` byte for
byte).

To watch it without a Discord account, run a pretend Discord (Linux):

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

```bash
TMPDIR=/run/user/1000/lantern-test LANTERN_DISCORD_APP_ID=1234567890123456789 lantern
```

Use `TMPDIR`, not `XDG_RUNTIME_DIR`, which would also hide your sound server.
