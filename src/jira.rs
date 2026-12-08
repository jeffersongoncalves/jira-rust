//! Jira Cloud REST client, the stored credentials and Atlassian Document
//! Format (ADF) helpers.

use crate::{get, text};
use serde_json::{Map, Value, json};
use std::path::PathBuf;

/// Message shown when a command needs credentials and none are saved.
pub const NOT_AUTHENTICATED: &str = "Not authenticated. Run \"jira auth:save\" first.";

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

pub struct Credentials {
    pub server: String,
    pub username: String,
    pub api_token: String,
    pub bearer: bool,
    pub project: Option<String>,
    pub board_id: Option<i64>,
}

impl Credentials {
    /// The saved credentials; None when the file is missing, malformed or
    /// lacks the server, username or token.
    pub fn load() -> Option<Self> {
        let data: Value =
            serde_json::from_str(&std::fs::read_to_string(config_path()).ok()?).ok()?;
        if !(data.is_object() || data.is_array()) {
            return None;
        }
        let field = |k: &str| get(&data, k).map(text);
        let credentials = Self {
            server: field("server").unwrap_or_default(),
            username: field("username").unwrap_or_default(),
            api_token: field("api_token").unwrap_or_default(),
            bearer: field("auth_type").as_deref() == Some("bearer"),
            project: field("project"),
            board_id: field("board_id").map(|b| crate::php_int(&b)),
        };
        (!credentials.server.is_empty()
            && !credentials.username.is_empty()
            && !credentials.api_token.is_empty())
        .then_some(credentials)
    }

    pub fn auth_type(&self) -> &'static str {
        if self.bearer { "bearer" } else { "basic" }
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = config_path();
        if let Some(dir) = path.parent().filter(|d| !d.is_dir()) {
            let mut builder = std::fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            builder.create(dir)?;
        }
        let data = json!({
            "server": self.server,
            "username": self.username,
            "api_token": self.api_token,
            "auth_type": self.auth_type(),
            "project": self.project,
            "board_id": self.board_id,
        });
        // json_encode(JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES), no trailing newline.
        std::fs::write(&path, crate::php_json_pretty(&data))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }
}

/// Human-readable message from a Jira error body: `errorMessages` and
/// `errors` joined with "; ", else `message`, else `HTTP <status>`.
pub fn error_message(status: u16, body: &Value) -> String {
    if status == 401 || status == 403 {
        return format!("Authentication failed (HTTP {status}). Check your credentials.");
    }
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
        return parts.join("; ");
    }
    body.get("message")
        .and_then(Value::as_str)
        .filter(|m| !m.is_empty())
        .map_or_else(|| format!("HTTP {status}"), str::to_string)
}

pub struct Client {
    base: String,
    agent: ureq::Agent,
    authorization: String,
}

type Query<'a> = [(&'a str, String)];

impl Client {
    pub fn new() -> Result<Self, String> {
        let credentials = Credentials::load().ok_or(NOT_AUTHENTICATED)?;
        let authorization = if credentials.bearer {
            format!("Bearer {}", credentials.api_token)
        } else {
            let pair = format!("{}:{}", credentials.username, credentials.api_token);
            format!("Basic {}", base64(pair.as_bytes()))
        };
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build();
        Ok(Self {
            base: credentials.server.trim_end_matches('/').to_string(),
            agent: config.into(),
            authorization,
        })
    }

    /// Every path is absolute (`/rest/...`), so like Guzzle it replaces any
    /// path on the server URL.
    fn url(&self, path: &str) -> String {
        let base = &self.base;
        let host_end = base
            .find("://")
            .and_then(|i| base[i + 3..].find('/').map(|j| i + 3 + j))
            .unwrap_or(base.len());
        format!("{}{path}", &base[..host_end])
    }

    fn prepare<B>(
        &self,
        request: ureq::RequestBuilder<B>,
        query: &Query,
    ) -> ureq::RequestBuilder<B> {
        request
            .header("Accept", "application/json")
            .header("Content-Type", "application/json")
            .header("Authorization", &self.authorization)
            .query_pairs(query.iter().map(|(k, v)| (*k, v.as_str())))
    }

    fn request(
        &self,
        method: &str,
        path: &str,
        query: &Query,
        body: Option<&Value>,
    ) -> Result<Value, String> {
        let url = self.url(path);
        let body = body.map(Value::to_string).unwrap_or_default();
        let response = match method {
            "POST" => self.prepare(self.agent.post(&url), query).send(body),
            "PUT" => self.prepare(self.agent.put(&url), query).send(body),
            "DELETE" => self.prepare(self.agent.delete(&url), query).call(),
            _ => self.prepare(self.agent.get(&url), query).call(),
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
