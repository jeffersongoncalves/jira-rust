//! Jira Cloud REST client, the stored credentials and Atlassian Document
//! Format (ADF) helpers.

use crate::oauth::Session;
use crate::{get, text};
use serde_json::{Map, Value, json};
use std::cell::{Cell, RefCell};
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;

/// The profile kept at the top level of the config file, where the PHP version
/// had its only login. The others live under `profiles`.
pub const DEFAULT_PROFILE: &str = "default";

static PROFILE: OnceLock<String> = OnceLock::new();

/// Fix the profile of this run: `--profile`, else `JIRA_PROFILE`, else the one
/// from `auth:use`. Only once, so an `auth:use` in another terminal cannot
/// redirect a running command.
pub fn select_profile(option: Option<String>) -> Result<(), String> {
    let name = option
        .or_else(|| std::env::var("JIRA_PROFILE").ok())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(active_profile);
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(format!(
            "Invalid profile name \"{name}\". Use letters, digits, \"-\", \"_\" and \".\"."
        ));
    }
    let _ = PROFILE.set(name);
    Ok(())
}

pub fn profile() -> &'static str {
    PROFILE.get().map_or(DEFAULT_PROFILE, String::as_str)
}

/// The profile `auth:use` picked.
pub fn active_profile() -> String {
    read_config()
        .and_then(|c| Some(c.get("active_profile")?.as_str()?.to_string()))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| DEFAULT_PROFILE.into())
}

/// Message shown when a command needs credentials and none are saved.
pub fn not_authenticated() -> String {
    match profile() {
        DEFAULT_PROFILE => {
            "Not authenticated. Run \"jira auth:login\" or \"jira auth:save\" first.".into()
        }
        name => no_such_profile(name),
    }
}

pub fn no_such_profile(name: &str) -> String {
    format!(
        "Profile \"{name}\" has no saved login. See \"jira auth:list\", or run \"jira auth:login --profile={name}\"."
    )
}

const REST_API: &str = "/rest/api/3/";
const AGILE_API: &str = "/rest/agile/1.0/";

pub fn rest(path: &str) -> String {
    format!("{REST_API}{path}")
}

pub fn agile(path: &str) -> String {
    format!("{AGILE_API}{path}")
}

/// Home directory the way the PHP version resolved it: HOME, then USERPROFILE,
/// then HOMEDRIVE+HOMEPATH, then `~`.
fn home() -> String {
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    var("HOME")
        .or_else(|| var("USERPROFILE"))
        .or_else(|| Some(format!("{}{}", var("HOMEDRIVE")?, var("HOMEPATH")?)))
        .unwrap_or_else(|| "~".into())
}

/// `~/.jira-cli/config.json`, the same file the PHP version wrote.
pub fn config_path() -> PathBuf {
    let sep = std::path::MAIN_SEPARATOR;
    PathBuf::from(format!("{}{sep}.jira-cli{sep}config.json", home()))
}

fn read_config() -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(config_path()).ok()?).ok()
}

/// What the config file holds for a profile.
fn entry<'a>(config: &'a Value, name: &str) -> Option<&'a Value> {
    match name {
        DEFAULT_PROFILE => Some(config),
        _ => config.get("profiles")?.get(name),
    }
}

/// The object under `key`, created when missing.
fn object<'a>(parent: &'a mut Map<String, Value>, key: &str) -> &'a mut Map<String, Value> {
    let slot = parent.entry(key).or_insert(Value::Null);
    if !slot.is_object() {
        *slot = json!({});
    }
    slot.as_object_mut().expect("just made an object")
}

/// Replace all a profile holds; None removes it.
fn replace_entry(config: &mut Map<String, Value>, name: &str, fields: Option<Map<String, Value>>) {
    match (name, fields) {
        (DEFAULT_PROFILE, fields) => {
            let old = std::mem::replace(config, fields.unwrap_or_default());
            let shared = ["active_profile", "profiles"];
            config.extend(
                old.into_iter()
                    .filter(|(k, _)| shared.contains(&k.as_str())),
            );
        }
        (_, Some(fields)) => {
            object(config, "profiles").insert(name.into(), Value::Object(fields));
        }
        (_, None) => {
            object(config, "profiles").shift_remove(name);
        }
    }
}

/// Read, change and write the config file. A file that is there but unreadable
/// is an error, not an empty one: it may hold every other profile.
fn update_config(change: impl FnOnce(&mut Map<String, Value>)) -> Result<(), String> {
    let path = config_path();
    let mut config = match std::fs::read_to_string(&path) {
        Ok(json) if !json.trim().is_empty() => match serde_json::from_str(&json) {
            Ok(Value::Object(config)) => config,
            // PHP writes an empty config as `[]`.
            Ok(Value::Array(items)) if items.is_empty() => Map::new(),
            _ => {
                return Err(format!(
                    "{} is not valid. Fix or delete it first.",
                    path.display()
                ));
            }
        },
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            return Err(format!("Could not read {}: {e}", path.display()));
        }
        _ => Map::new(),
    };
    change(&mut config);
    write_config(&Value::Object(config))
        .map_err(|e| format!("Could not write {}: {e}", path.display()))
}

pub fn load_session() -> Option<Session> {
    Session::from_json(entry(&read_config()?, profile())?.get("oauth")?)
}

/// Save an `auth:login` session next to whatever else the profile holds.
pub fn save_session(session: &Session) -> Result<(), String> {
    update_config(|config| {
        let fields = match profile() {
            DEFAULT_PROFILE => config,
            name => object(object(config, "profiles"), name),
        };
        fields.insert("oauth".into(), session.to_json());
    })
}

/// Every profile with a usable login, the default one first.
pub fn profiles() -> Vec<(String, Credentials)> {
    let Some(config) = read_config() else {
        return Vec::new();
    };
    let named = config.get("profiles").and_then(Value::as_object);
    std::iter::once((DEFAULT_PROFILE, &config))
        .chain(named.into_iter().flatten().map(|(k, v)| (k.as_str(), v)))
        .filter_map(|(name, data)| Some((name.to_string(), Credentials::from_json(data)?)))
        .collect()
}

pub fn activate_profile(name: &str) -> Result<(), String> {
    update_config(|config| {
        config.insert("active_profile".into(), name.into());
    })
}

/// Forget a profile's login; the default one takes over if it was active.
pub fn remove_profile(name: &str) -> Result<(), String> {
    let was_active = active_profile() == name;
    update_config(|config| {
        replace_entry(config, name, None);
        if was_active {
            config.shift_remove("active_profile");
        }
    })
}

fn write_config(data: &Value) -> std::io::Result<()> {
    let path = config_path();
    if let Some(dir) = path.parent().filter(|d| !d.is_dir()) {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(dir)?;
    }
    // Write aside and rename: a token refresh may race with another jira reading the file.
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    // json_encode(JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES), no trailing newline.
    let result = options
        .open(&tmp)
        .and_then(|mut file| file.write_all(crate::php_json_pretty(data).as_bytes()))
        .and_then(|()| std::fs::rename(&tmp, &path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

pub struct Credentials {
    pub server: String,
    pub username: String,
    pub api_token: String,
    pub bearer: bool,
    pub project: Option<String>,
    pub board_id: Option<i64>,
    /// An `auth:login` session, which wins over the API token.
    pub oauth: Option<Session>,
}

impl Credentials {
    /// The profile's credentials; None when the file is missing, malformed or
    /// lacks both a session and the server, username or token.
    pub fn load() -> Option<Self> {
        Self::from_json(entry(&read_config()?, profile())?)
    }

    fn from_json(data: &Value) -> Option<Self> {
        if !(data.is_object() || data.is_array()) {
            return None;
        }
        let field = |k: &str| get(data, k).map(text);
        let oauth = data.get("oauth").and_then(Session::from_json);
        let credentials = Self {
            server: match &oauth {
                Some(session) => session.site.server.clone(),
                None => field("server").unwrap_or_default(),
            },
            username: field("username").unwrap_or_default(),
            api_token: field("api_token").unwrap_or_default(),
            bearer: field("auth_type").as_deref() == Some("bearer"),
            project: field("project"),
            board_id: field("board_id").map(|b| crate::php_int(&b)),
            oauth,
        };
        (credentials.oauth.is_some()
            || (!credentials.server.is_empty()
                && !credentials.username.is_empty()
                && !credentials.api_token.is_empty()))
        .then_some(credentials)
    }

    pub fn auth_type(&self) -> &'static str {
        match (&self.oauth, self.bearer) {
            (Some(_), _) => "oauth",
            (None, true) => "bearer",
            (None, false) => "basic",
        }
    }

    /// Save the API token, replacing the profile's `auth:login` session.
    pub fn save(&self) -> Result<(), String> {
        let mut fields = Map::new();
        fields.insert("server".into(), json!(self.server));
        fields.insert("username".into(), json!(self.username));
        fields.insert("api_token".into(), json!(self.api_token));
        fields.insert("auth_type".into(), json!(self.auth_type()));
        fields.insert("project".into(), json!(self.project));
        fields.insert("board_id".into(), json!(self.board_id));
        update_config(|config| replace_entry(config, profile(), Some(fields)))
    }
}

/// Human-readable message from a Jira error body: `errorMessages` and
/// `errors` joined with "; ", else `message`, else `HTTP <status>`.
pub fn error_message(status: u16, body: &Value) -> String {
    if status == 401 || status == 403 {
        return format!("Authentication failed (HTTP {status}). Check your credentials.");
    }
    error_details(body).unwrap_or_else(|| format!("HTTP {status}"))
}

fn error_details(body: &Value) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(Value::Array(messages)) = body.get("errorMessages") {
        parts.extend(messages.iter().map(text));
    }
    match body.get("errors") {
        Some(Value::Object(errors)) => parts.extend(errors.values().map(text)),
        Some(Value::Array(errors)) => parts.extend(errors.iter().map(text)),
        _ => {}
    }
    if !parts.is_empty() {
        return Some(parts.join("; "));
    }
    body.get("message")
        .and_then(Value::as_str)
        .filter(|m| !m.is_empty())
        .map(str::to_string)
}

enum Auth {
    /// A fixed Authorization header.
    Header(String),
    OAuth(Box<RefCell<Session>>),
}

pub struct Client {
    /// What the absolute API paths are appended to.
    root: String,
    agent: ureq::Agent,
    auth: Auth,
    /// With several profiles, where the first write goes; shown once.
    destination: Cell<Option<String>>,
}

type Query<'a> = [(&'a str, String)];

impl Client {
    pub fn new() -> Result<Self, String> {
        let credentials = Credentials::load().ok_or_else(not_authenticated)?;
        let destination =
            (profiles().len() > 1).then(|| format!("  [{}] {}", profile(), credentials.server));
        let (root, auth) = if let Some(session) = credentials.oauth {
            (
                session.api_root(),
                Auth::OAuth(Box::new(RefCell::new(session))),
            )
        } else {
            let header = if credentials.bearer {
                format!("Bearer {}", credentials.api_token)
            } else {
                let pair = format!("{}:{}", credentials.username, credentials.api_token);
                format!("Basic {}", base64(pair.as_bytes()))
            };
            (host_root(&credentials.server), Auth::Header(header))
        };
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build();
        Ok(Self {
            root,
            agent: config.into(),
            auth,
            destination: Cell::new(destination),
        })
    }

    /// Checked on every request, since a session can expire between two.
    fn authorization(&self) -> Result<String, String> {
        match &self.auth {
            Auth::Header(header) => Ok(header.clone()),
            Auth::OAuth(session) => Ok(format!("Bearer {}", session.borrow_mut().access_token()?)),
        }
    }

    fn prepare<B>(
        request: ureq::RequestBuilder<B>,
        authorization: &str,
        query: &Query,
    ) -> ureq::RequestBuilder<B> {
        request
            .header("Accept", "application/json")
            .header("Content-Type", "application/json")
            .header("Authorization", authorization)
            .query_pairs(query.iter().map(|(k, v)| (*k, v.as_str())))
    }

    fn request(
        &self,
        method: &str,
        path: &str,
        query: &Query,
        body: Option<&Value>,
    ) -> Result<Value, String> {
        let url = format!("{}{path}", self.root);
        let auth = self.authorization()?;
        if method != "GET" {
            // On stderr: stdout is for the command's own output.
            if let Some(destination) = self.destination.take() {
                eprintln!("{destination}");
            }
        }
        let body = body.map(Value::to_string).unwrap_or_default();
        let response = match method {
            "POST" => Self::prepare(self.agent.post(&url), &auth, query).send(body),
            "PUT" => Self::prepare(self.agent.put(&url), &auth, query).send(body),
            "DELETE" => Self::prepare(self.agent.delete(&url), &auth, query).call(),
            _ => Self::prepare(self.agent.get(&url), &auth, query).call(),
        };
        let mut response = response.map_err(|e| format!("HTTP request failed: {e}"))?;
        let status = response.status().as_u16();
        let text = response
            .body_mut()
            .with_config()
            .limit(256 * 1024 * 1024)
            .read_to_string()
            .map_err(|e| format!("HTTP request failed: {e}"))?;
        let decoded = match serde_json::from_str(&text) {
            Ok(v @ (Value::Object(_) | Value::Array(_))) => v,
            _ => Value::Object(Map::new()),
        };
        if matches!(status, 401 | 403) && matches!(self.auth, Auth::OAuth(_)) {
            return Err(oauth_error(status, &decoded));
        }
        if status >= 400 {
            return Err(error_message(status, &decoded));
        }
        Ok(decoded)
    }

    pub fn get(&self, path: &str, query: &Query) -> Result<Value, String> {
        self.request("GET", path, query, None)
    }

    pub fn post(&self, path: &str, body: &Value) -> Result<Value, String> {
        self.request("POST", path, &[], Some(body))
    }

    pub fn put(&self, path: &str, body: &Value) -> Result<Value, String> {
        self.request("PUT", path, &[], Some(body))
    }

    pub fn delete(&self, path: &str) -> Result<Value, String> {
        self.request("DELETE", path, &[], None)
    }
}

/// Scheme and host of the server URL. Every API path is absolute (`/rest/...`),
/// so like Guzzle it replaces any path on the server URL.
fn host_root(server: &str) -> String {
    let host_end = server
        .find("://")
        .and_then(|i| server[i + 3..].find('/').map(|j| i + 3 + j))
        .unwrap_or(server.len());
    server[..host_end].to_string()
}

/// A missing scope and a dead session both come back as 401, so keep what
/// Atlassian said.
fn oauth_error(status: u16, body: &Value) -> String {
    let said = error_details(body)
        .map(|m| format!(": {m}"))
        .unwrap_or_default();
    format!(
        "Jira refused the request (HTTP {status}{said}). Check the app's permissions and yours, then run \"jira auth:login\" again."
    )
}

fn base64(bytes: &[u8]) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(CHARS[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

// --- Atlassian Document Format ---------------------------------------------

/// Plain text of an ADF node: its `text`, or its children's text with a
/// newline after each paragraph (the Worklog DTO leaves the newlines out).
pub fn adf_text(node: &Value, paragraph_newline: bool) -> String {
    if let Some(t) = get(node, "text") {
        return text(t);
    }
    let mut out = String::new();
    if let Some(Value::Array(children)) = get(node, "content") {
        for child in children {
            out.push_str(&adf_text(child, paragraph_newline));
            if paragraph_newline && child.get("type").and_then(Value::as_str) == Some("paragraph") {
                out.push('\n');
            }
        }
    }
    out
}

/// A comment/description field: a string as is, ADF as plain text.
pub fn body_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(v @ Value::Object(_)) => adf_text(v, true),
        _ => String::new(),
    }
}

pub fn paragraph(text: &str) -> Value {
    json!({"type": "paragraph", "content": [{"type": "text", "text": text}]})
}

pub fn heading(text: &str, level: usize) -> Value {
    json!({"type": "heading", "attrs": {"level": level}, "content": [{"type": "text", "text": text}]})
}

pub fn bullet_list(items: &[String]) -> Value {
    let items: Vec<Value> = items
        .iter()
        .map(|i| json!({"type": "listItem", "content": [paragraph(i)]}))
        .collect();
    json!({"type": "bulletList", "content": items})
}

pub fn doc(content: Vec<Value>) -> Value {
    json!({"type": "doc", "version": 1, "content": content})
}

/// PHP's trim() character set.
pub fn php_trim(s: &str) -> &str {
    s.trim_matches([' ', '\t', '\n', '\r', '\0', '\x0B'])
}

/// `#`/`##`/`###` or `-`/`*` marker followed by whitespace and text.
fn marked(line: &str, marker: impl Fn(&str) -> Option<usize>) -> Option<(usize, &str)> {
    let n = marker(line)?;
    let rest = &line[n..];
    let body = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '\x0B');
    (body.len() < rest.len() && !body.is_empty()).then_some((n, body))
}

/// Simple markdown (headings, bullet lists, paragraphs) to ADF content nodes.
pub fn from_markdown(markdown: &str) -> Vec<Value> {
    let mut nodes = Vec::new();
    let mut paragraph_lines: Vec<String> = Vec::new();
    let mut bullets: Vec<String> = Vec::new();
    let flush_paragraph = |nodes: &mut Vec<Value>, lines: &mut Vec<String>| {
        if !lines.is_empty() {
            nodes.push(paragraph(&lines.join(" ")));
            lines.clear();
        }
    };
    let flush_bullets = |nodes: &mut Vec<Value>, items: &mut Vec<String>| {
        if !items.is_empty() {
            nodes.push(bullet_list(items));
            items.clear();
        }
    };
    let normalized = php_trim(markdown).replace("\r\n", "\n");
    for line in normalized.split(['\n', '\r']) {
        let trimmed = php_trim(line);
        if trimmed.is_empty() {
            flush_paragraph(&mut nodes, &mut paragraph_lines);
            flush_bullets(&mut nodes, &mut bullets);
            continue;
        }
        let hashes = |l: &str| {
            let n = l.chars().take_while(|c| *c == '#').count();
            (1..=3).contains(&n).then_some(n)
        };
        if let Some((level, title)) = marked(trimmed, hashes) {
            flush_paragraph(&mut nodes, &mut paragraph_lines);
            flush_bullets(&mut nodes, &mut bullets);
            nodes.push(heading(title, level));
            continue;
        }
        let dash = |l: &str| l.starts_with(['-', '*']).then_some(1);
        if let Some((_, item)) = marked(trimmed, dash) {
            flush_paragraph(&mut nodes, &mut paragraph_lines);
            bullets.push(item.to_string());
            continue;
        }
        flush_bullets(&mut nodes, &mut bullets);
        paragraph_lines.push(trimmed.to_string());
    }
    flush_paragraph(&mut nodes, &mut paragraph_lines);
    flush_bullets(&mut nodes, &mut bullets);
    nodes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_markdown_to_adf() {
        assert_eq!(from_markdown("Hello world"), vec![paragraph("Hello world")]);
        let md = "### Heading\r\n\r\nSome intro\ntext.\n\n- item one\n* item two\n#### four\n---";
        assert_eq!(
            from_markdown(md),
            vec![
                heading("Heading", 3),
                paragraph("Some intro text."),
                bullet_list(&["item one".into(), "item two".into()]),
                paragraph("#### four ---"),
            ]
        );
        assert_eq!(
            doc(vec![paragraph("x")]),
            json!({"type": "doc", "version": 1, "content": [paragraph("x")]})
        );
    }

    #[test]
    fn extracts_adf_text() {
        let adf = json!({"type": "doc", "content": [
            {"type": "paragraph", "content": [{"type": "text", "text": "a"}, {"type": "text", "text": "b"}]},
            {"type": "paragraph", "content": [{"type": "text", "text": "c"}]}
        ]});
        assert_eq!(adf_text(&adf, true), "ab\nc\n");
        assert_eq!(adf_text(&adf, false), "abc");
        assert_eq!(body_text(Some(&json!("plain"))), "plain");
    }

    #[test]
    fn extracts_error_messages() {
        assert_eq!(
            error_message(
                400,
                &json!({"errorMessages": ["a"], "errors": {"summary": "b"}})
            ),
            "a; b"
        );
        assert_eq!(error_message(500, &json!({"message": "m"})), "m");
        assert!(
            oauth_error(
                403,
                &json!({"errorMessages": ["No permission"], "errors": {}})
            )
            .contains("(HTTP 403: No permission)")
        );
        assert_eq!(error_message(404, &json!({})), "HTTP 404");
        assert_eq!(
            error_message(401, &json!({})),
            "Authentication failed (HTTP 401). Check your credentials."
        );
    }

    #[test]
    fn encodes_base64() {
        assert_eq!(
            base64(b"user@example.com:tok"),
            "dXNlckBleGFtcGxlLmNvbTp0b2s="
        );
        assert_eq!(base64(b"ab"), "YWI=");
        assert_eq!(base64(b"abc"), "YWJj");
    }
}
