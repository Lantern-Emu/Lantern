//! Google Drive save sync: uploads a game's battery saves to a "Lantern Saves" folder on
//! Google Drive and brings them back on another computer or Steam Deck.
//!
//! Sign-in uses Google's device flow (a short code typed on a phone or computer), so it
//! works in Steam Deck Game Mode without a browser. Only the `drive.file` scope is asked
//! for: Lantern sees the files it made and nothing else on the account.
//!
//! Sync is per file, newest wins: a save only on one side is copied to the other; when
//! both have it, the newer one replaces the older. A local save about to be replaced is
//! backed up first (the bank backups folder).
//!
//! The OAuth client (Google Cloud project, "TVs and Limited Input devices" type) comes
//! from, in order: LANTERN_GDRIVE_CLIENT_ID / _SECRET at run time, `client_id` /
//! `client_secret` in gdrive.toml, or the same variables at build time. docs/SYNC.md
//! says how to make one.

use crate::config::{config_dir, data_dir, expand, write_atomic, Game};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, SystemTime};

const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
const FOLDER: &str = "Lantern Saves";
const FOLDER_TYPE: &str = "application/vnd.google-apps.folder";
const API: &str = "https://www.googleapis.com/drive/v3";
const UPLOAD: &str = "https://www.googleapis.com/upload/drive/v3";
/// Times closer than this count as the same save (filesystems round differently).
const SAME: i64 = 2;

#[derive(Serialize, Deserialize, Default)]
struct Store {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    client_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    client_secret: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    refresh_token: Option<String>,
    /// The linked account, shown in the menu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    email: Option<String>,
}

fn store_path() -> PathBuf {
    config_dir().join("gdrive.toml")
}

fn load() -> Store {
    std::fs::read_to_string(store_path()).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
}

fn save(s: &Store) -> Result<(), String> {
    let t = toml::to_string(s).map_err(|e| e.to_string())?;
    let p = store_path();
    write_atomic(&p, t.as_bytes()).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn client() -> Option<(String, String)> {
    let s = load();
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
    let id = env("LANTERN_GDRIVE_CLIENT_ID").or(s.client_id).or(option_env!("LANTERN_GDRIVE_CLIENT_ID").map(String::from))?;
    let secret = env("LANTERN_GDRIVE_CLIENT_SECRET").or(s.client_secret).or(option_env!("LANTERN_GDRIVE_CLIENT_SECRET").map(String::from)).unwrap_or_default();
    Some((id, secret))
}

/// The linked Google account (its address when known), if any.
pub fn linked() -> Option<String> {
    let s = load();
    s.refresh_token.map(|_| s.email.unwrap_or_else(|| "Google Drive".into()))
}

/// Forgets the account on this device (and asks Google to revoke the sign-in).
pub fn unlink() -> Result<(), String> {
    let mut s = load();
    if let Some(t) = s.refresh_token.take() {
        std::thread::spawn(move || {
            let _ = ureq::post("https://oauth2.googleapis.com/revoke").timeout(Duration::from_secs(15)).send_form(&[("token", &t)]);
        });
    }
    s.email = None;
    save(&s)
}

/// What the background job reports.
pub enum Msg {
    /// Sign in: open `url` on any device and type `code`.
    Code { url: String, code: String },
    Progress(String),
    Done(String),
    Failed(String),
}

/// Links Google Drive if needed, then syncs these games' saves (none: only link).
pub fn start(games: Vec<Game>) -> Receiver<Msg> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let m = match run(&games, &tx) {
            Ok(s) => Msg::Done(s),
            Err(e) => Msg::Failed(e),
        };
        let _ = tx.send(m);
    });
    rx
}

fn run(games: &[Game], tx: &Sender<Msg>) -> Result<String, String> {
    let (id, secret) = client().ok_or("Google Drive sync needs a Google API client first: see docs/SYNC.md (Lantern's GitHub page).")?;
    let token = match load().refresh_token {
        Some(r) => match refresh(&id, &secret, &r) {
            Ok(t) => t,
            Err(Revoked) => link(&id, &secret, tx)?,
            Err(Other(e)) => return Err(e),
        },
        None => link(&id, &secret, tx)?,
    };
    if games.is_empty() {
        return Ok(format!("Linked Google Drive ({})", linked().unwrap_or_default()));
    }
    let d = Drive { token };
    let root = d.folder()?;
    let mut tree = Tree::load(&d, root)?;
    let (mut up, mut down) = (0, 0);
    for (i, g) in games.iter().enumerate() {
        if games.len() > 1 {
            let _ = tx.send(Msg::Progress(format!("Syncing saves {}/{}: {}", i + 1, games.len(), g.title)));
        } else {
            let _ = tx.send(Msg::Progress(format!("Syncing {} with Google Drive…", g.title)));
        }
        let (u, dn) = sync_game(&d, &mut tree, g).map_err(|e| format!("{}: {e}", g.title))?;
        up += u;
        down += dn;
    }
    Ok(match (up, down) {
        (0, 0) => "Saves already match Google Drive".into(),
        _ => format!("Google Drive sync: {up} uploaded, {down} downloaded"),
    })
}

enum RefreshErr {
    Revoked,
    Other(String),
}
use RefreshErr::*;

fn refresh(id: &str, secret: &str, rt: &str) -> Result<String, RefreshErr> {
    let r = ureq::post("https://oauth2.googleapis.com/token")
        .timeout(Duration::from_secs(30))
        .send_form(&[("client_id", id), ("client_secret", secret), ("refresh_token", rt), ("grant_type", "refresh_token")]);
    match r {
        Ok(resp) => {
            let v: Value = resp.into_json().map_err(|e| Other(e.to_string()))?;
            v["access_token"].as_str().map(String::from).ok_or(Other("Google sent no access token".into()))
        }
        Err(ureq::Error::Status(400 | 401, _)) => Err(Revoked),
        Err(e) => Err(Other(net(e))),
    }
}

fn net(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(c, r) => {
            let body = r.into_string().unwrap_or_default();
            let msg = serde_json::from_str::<Value>(&body).ok().and_then(|v| v["error"]["message"].as_str().or(v["error_description"].as_str()).map(String::from));
            format!("Google Drive said {c}{}", msg.map(|m| format!(": {m}")).unwrap_or_default())
        }
        ureq::Error::Transport(t) => format!("couldn't reach Google ({t})"),
    }
}

/// Device-flow sign-in: shows a code, waits for the player to allow it, keeps the token.
fn link(id: &str, secret: &str, tx: &Sender<Msg>) -> Result<String, String> {
    let v: Value = ureq::post("https://oauth2.googleapis.com/device/code")
        .timeout(Duration::from_secs(30))
        .send_form(&[("client_id", id), ("scope", SCOPE)])
        .map_err(net)?
        .into_json()
        .map_err(|e| e.to_string())?;
    let (Some(dc), Some(code)) = (v["device_code"].as_str(), v["user_code"].as_str()) else { return Err("Google didn't send a sign-in code".into()) };
    let url = v["verification_url"].as_str().or(v["verification_uri"].as_str()).unwrap_or("https://www.google.com/device").to_string();
    let _ = tx.send(Msg::Code { url, code: code.to_string() });
    let mut wait = v["interval"].as_u64().unwrap_or(5).max(1);
    let until = SystemTime::now() + Duration::from_secs(v["expires_in"].as_u64().unwrap_or(1800));
    loop {
        std::thread::sleep(Duration::from_secs(wait));
        if SystemTime::now() > until {
            return Err("The sign-in code expired; try again".into());
        }
        let r = ureq::post("https://oauth2.googleapis.com/token").timeout(Duration::from_secs(30)).send_form(&[
            ("client_id", id),
            ("client_secret", secret),
            ("device_code", dc),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ]);
        let v: Value = match r {
            Ok(resp) => resp.into_json().map_err(|e| e.to_string())?,
            Err(ureq::Error::Status(_, resp)) => {
                let v: Value = resp.into_json().unwrap_or(Value::Null);
                match v["error"].as_str() {
                    Some("authorization_pending") => continue,
                    Some("slow_down") => {
                        wait += 5;
                        continue;
                    }
                    Some("access_denied") => return Err("Google Drive wasn't allowed".into()),
                    Some("expired_token") => return Err("The sign-in code expired; try again".into()),
                    Some(e) => return Err(format!("Google sign-in failed: {e}")),
                    None => return Err("Google sign-in failed".into()),
                }
            }
            Err(e) => return Err(net(e)),
        };
        let access = v["access_token"].as_str().ok_or("Google sent no access token")?.to_string();
        let mut s = load();
        s.refresh_token = v["refresh_token"].as_str().map(String::from).or(s.refresh_token);
        s.email = Drive { token: access.clone() }.email();
        save(&s)?;
        return Ok(access);
    }
}

struct Drive {
    token: String,
}

/// A save file on Drive.
#[derive(Clone)]
struct Remote {
    id: String,
    name: String,
    time: i64,
    title: Option<String>,
    /// The Drive folder it's in.
    parent: String,
}

/// "Lantern Saves" on Drive: a folder per game, each with that game's save files.
/// (Lantern 0.1.2 and older kept every save loose in the top folder; those move into
/// their game's folder at the next sync.)
struct Tree {
    root: String,
    /// Game folders: (id, name).
    folders: Vec<(String, String)>,
    files: Vec<Remote>,
}

impl Tree {
    fn load(d: &Drive, root: String) -> Result<Tree, String> {
        let (mut files, folders) = d.list(&root)?;
        for (id, _) in &folders {
            files.extend(d.list(id)?.0);
        }
        Ok(Tree { root, folders, files })
    }

    /// The folder for this game (by title), made if it isn't there yet.
    fn game_folder(&mut self, d: &Drive, title: &str) -> Result<String, String> {
        let name = folder_name(title);
        if let Some((id, _)) = self.folders.iter().find(|f| f.1 == name) {
            return Ok(id.clone());
        }
        let id = d.make_folder(&name, Some(&self.root))?;
        self.folders.push((id.clone(), name));
        Ok(id)
    }
}

/// A game's folder name on Drive: its title, without slashes.
fn folder_name(title: &str) -> String {
    let t: String = title.chars().map(|c| if c == '/' || c == '\\' { '-' } else { c }).collect();
    if t.trim().is_empty() { "Untitled".into() } else { t.trim().to_string() }
}

impl Drive {
    fn get(&self, url: &str) -> ureq::Request {
        ureq::get(url).set("Authorization", &format!("Bearer {}", self.token)).timeout(Duration::from_secs(60))
    }

    fn email(&self) -> Option<String> {
        let v: Value = self.get(&format!("{API}/about")).query("fields", "user(emailAddress)").call().ok()?.into_json().ok()?;
        v["user"]["emailAddress"].as_str().map(String::from)
    }

    /// The "Lantern Saves" folder Lantern made (found again from any device), or a new one.
    fn folder(&self) -> Result<String, String> {
        let q = format!("name = '{FOLDER}' and mimeType = '{FOLDER_TYPE}' and 'root' in parents and trashed = false");
        let v: Value = self.get(&format!("{API}/files")).query("q", &q).query("fields", "files(id)").call().map_err(net)?.into_json().map_err(|e| e.to_string())?;
        if let Some(id) = v["files"][0]["id"].as_str() {
            return Ok(id.to_string());
        }
        self.make_folder(FOLDER, None)
    }

    fn make_folder(&self, name: &str, parent: Option<&str>) -> Result<String, String> {
        let mut meta = json!({"name": name, "mimeType": FOLDER_TYPE});
        if let Some(p) = parent {
            meta["parents"] = json!([p]);
        }
        let v: Value = ureq::post(&format!("{API}/files"))
            .set("Authorization", &format!("Bearer {}", self.token))
            .timeout(Duration::from_secs(60))
            .send_json(meta)
            .map_err(net)?
            .into_json()
            .map_err(|e| e.to_string())?;
        v["id"].as_str().map(String::from).ok_or(format!("couldn't make the folder {name} on Google Drive"))
    }

    /// Moves a file from one folder to another (contents and dates unchanged).
    fn move_file(&self, id: &str, from: &str, to: &str) -> Result<(), String> {
        ureq::request("PATCH", &format!("{API}/files/{id}"))
            .query("addParents", to)
            .query("removeParents", from)
            .set("Authorization", &format!("Bearer {}", self.token))
            .timeout(Duration::from_secs(60))
            .send_json(json!({}))
            .map_err(net)?;
        Ok(())
    }

    /// The save files and the folders directly in `folder`.
    fn list(&self, folder: &str) -> Result<(Vec<Remote>, Vec<(String, String)>), String> {
        let mut out = Vec::new();
        let mut dirs = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let mut r = self
                .get(&format!("{API}/files"))
                .query("q", &format!("'{folder}' in parents and trashed = false"))
                .query("fields", "nextPageToken, files(id, name, mimeType, modifiedTime, appProperties)")
                .query("pageSize", "1000");
            if let Some(p) = &page {
                r = r.query("pageToken", p);
            }
            let v: Value = r.call().map_err(net)?.into_json().map_err(|e| e.to_string())?;
            for f in v["files"].as_array().into_iter().flatten() {
                let (Some(id), Some(name)) = (f["id"].as_str(), f["name"].as_str()) else { continue };
                if f["mimeType"].as_str() == Some(FOLDER_TYPE) {
                    dirs.push((id.to_string(), name.to_string()));
                    continue;
                }
                let time = f["modifiedTime"].as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|t| t.timestamp()).unwrap_or(0);
                out.push(Remote { id: id.into(), name: name.into(), time, title: f["appProperties"]["title"].as_str().map(String::from), parent: folder.to_string() });
            }
            match v["nextPageToken"].as_str() {
                Some(p) => page = Some(p.to_string()),
                None => return Ok((out, dirs)),
            }
        }
    }

    fn download(&self, id: &str) -> Result<Vec<u8>, String> {
        let mut buf = Vec::new();
        let r = self.get(&format!("{API}/files/{id}")).query("alt", "media").call().map_err(net)?;
        std::io::Read::read_to_end(&mut r.into_reader(), &mut buf).map_err(|e| e.to_string())?;
        Ok(buf)
    }

    /// Uploads `bytes` as a new file in `folder`, or over file `id`; Drive's modified time
    /// is set to the local file's so the other devices can compare.
    fn upload(&self, folder: &str, id: Option<&str>, name: &str, title: &str, time: i64, bytes: &[u8]) -> Result<(), String> {
        let when = chrono::DateTime::from_timestamp(time, 0).unwrap_or_default().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let mut meta = json!({"name": name, "modifiedTime": when, "appProperties": {"title": title}});
        if id.is_none() {
            meta["parents"] = json!([folder]);
        }
        let boundary = "lantern-save-boundary-7f3a9c";
        let mut body = format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n--{boundary}\r\nContent-Type: application/octet-stream\r\n\r\n").into_bytes();
        body.extend_from_slice(bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let (method, url) = match id {
            Some(id) => ("PATCH", format!("{UPLOAD}/files/{id}")),
            None => ("POST", format!("{UPLOAD}/files")),
        };
        ureq::request(method, &url)
            .query("uploadType", "multipart")
            .set("Authorization", &format!("Bearer {}", self.token))
            .set("Content-Type", &format!("multipart/related; boundary={boundary}"))
            .timeout(Duration::from_secs(120))
            .send_bytes(&body)
            .map_err(net)?;
        Ok(())
    }
}

fn stem(g: &Game) -> String {
    expand(&g.path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The profile part of a save's file name: "" for Main, "@name" for the others.
fn suffix<'a>(name: &'a str, stem: &str) -> Option<&'a str> {
    let rest = name.strip_prefix(stem)?.strip_suffix(".srm")?;
    (rest.is_empty() || rest.starts_with('@')).then_some(rest)
}

fn mtime(p: &std::path::Path) -> i64 {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().map(|t| chrono::DateTime::<chrono::Utc>::from(t).timestamp()).unwrap_or(0)
}

/// Syncs one game's battery saves (every profile). Returns (uploaded, downloaded).
fn sync_game(d: &Drive, tree: &mut Tree, g: &Game) -> Result<(usize, usize), String> {
    let stem = stem(g);
    if stem.is_empty() {
        return Ok((0, 0));
    }
    let dir = data_dir().join("saves");
    let remote = tree.files.clone();
    // Saves on Drive: by this ROM's file name, or (a differently named ROM on another
    // device) by the game's title.
    let mut theirs: Vec<(String, &Remote)> = remote.iter().filter_map(|r| suffix(&r.name, &stem).map(|s| (s.to_string(), r))).collect();
    // This game's folder on Drive, looked up (or made) only once something goes in it.
    let mut folder: Option<String> = None;
    if theirs.is_empty() {
        theirs = remote
            .iter()
            .filter(|r| r.title.as_deref() == Some(g.title.as_str()) && r.name.ends_with(".srm"))
            .map(|r| {
                let base = r.name.trim_end_matches(".srm");
                (base.find('@').map(|i| base[i..].to_string()).unwrap_or_default(), r)
            })
            .collect();
    }
    let mut ours: Vec<String> = Vec::new();
    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if let Some(s) = suffix(&n, &stem) {
            ours.push(s.to_string());
        }
    }
    let (mut up, mut down) = (0, 0);
    let mut all: Vec<String> = ours.iter().cloned().chain(theirs.iter().map(|t| t.0.clone())).collect();
    all.sort();
    all.dedup();
    for s in all {
        let name = format!("{stem}{s}.srm");
        let path = dir.join(&name);
        let remote = theirs.iter().find(|t| t.0 == s).map(|t| t.1);
        let local = ours.contains(&s).then(|| mtime(&path));
        match (local, remote) {
            (Some(lt), r) if r.is_none_or(|r| lt > r.time + SAME) => {
                let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
                let f = match &folder {
                    Some(f) => f.clone(),
                    None => folder.insert(tree.game_folder(d, &g.title)?).clone(),
                };
                d.upload(&f, r.filter(|r| r.name == name).map(|r| r.id.as_str()), &name, &g.title, lt, &bytes)?;
                up += 1;
            }
            (lt, Some(r)) if lt.is_none_or(|lt| r.time > lt + SAME) => {
                let bytes = d.download(&r.id)?;
                if path.exists() {
                    crate::bank::backup(&g.title, &path)?;
                }
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                write_atomic(&path, &bytes).map_err(|e| e.to_string())?;
                if let Ok(f) = std::fs::File::options().write(true).open(&path) {
                    let _ = f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(r.time.max(0) as u64));
                }
                down += 1;
            }
            _ => {}
        }
    }
    // Saves left loose in the top folder by Lantern 0.1.2 and older: into this game's folder.
    let root = tree.root.clone();
    for (_, r) in theirs.iter().filter(|t| t.1.parent == root) {
        let f = match &folder {
            Some(f) => f.clone(),
            None => folder.insert(tree.game_folder(d, &g.title)?).clone(),
        };
        d.move_file(&r.id, &root, &f)?;
    }
    Ok((up, down))
}

#[cfg(test)]
mod tests {
    use super::{folder_name, suffix};

    #[test]
    fn game_folder_names() {
        assert_eq!(folder_name("Pokémon Emerald"), "Pokémon Emerald");
        assert_eq!(folder_name("Red/Blue"), "Red-Blue");
        assert_eq!(folder_name("  "), "Untitled");
    }

    #[test]
    fn profile_suffix() {
        assert_eq!(suffix("Emerald.srm", "Emerald"), Some(""));
        assert_eq!(suffix("Emerald@Nuzlocke.srm", "Emerald"), Some("@Nuzlocke"));
        assert_eq!(suffix("Emerald Kaizo.srm", "Emerald"), None);
        assert_eq!(suffix("Emerald.state", "Emerald"), None);
    }
}
