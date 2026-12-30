//! OAuth 2.0 (3LO) against the user's own Atlassian app: browser login with a
//! localhost callback, site lookup and token refresh.

use crate::jira;
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Everything the commands need. Jira Software (boards, sprints, epics) only
/// has granular scopes.
pub const SCOPES: &str = "read:jira-work write:jira-work read:jira-user \
    read:board-scope:jira-software read:project:jira read:sprint:jira-software \
    write:sprint:jira-software write:epic:jira-software";

const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);
/// Refresh this many seconds before the access token really expires.
const EXPIRY_MARGIN: u64 = 60;

fn env_url(name: &str, default: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| default.into())
        .trim_end_matches('/')
        .to_string()
}

fn auth_url() -> String {
    env_url("JIRA_OAUTH_AUTH_URL", "https://auth.atlassian.com")
}

fn api_url() -> String {
    env_url("JIRA_OAUTH_API_URL", "https://api.atlassian.com")
}

pub struct App {
    pub client_id: String,
    pub client_secret: String,
}

pub struct Tokens {
    pub access_token: String,
    pub refresh_token: String,
    /// Unix timestamp.
    pub expires_at: u64,
}

pub struct Site {
    pub cloud_id: String,
    pub server: String,
}

/// A saved `auth:login`.
pub struct Session {
    pub app: App,
    pub tokens: Tokens,
    pub site: Site,
    /// Random, set by each login: tells one saved login from another.
    pub id: String,
}

impl Session {
    pub fn from_json(data: &Value) -> Option<Self> {
        let field = |k: &str| string(data, k).map(str::to_string);
        Some(Self {
            app: App {
                client_id: field("client_id")?,
                client_secret: field("client_secret")?,
            },
            tokens: Tokens {
                access_token: field("access_token")?,
                refresh_token: field("refresh_token")?,
                expires_at: data.get("expires_at").and_then(Value::as_u64).unwrap_or(0),
            },
            site: Site {
                cloud_id: field("cloud_id")?,
                server: field("server")?,
            },
            id: field("session_id").unwrap_or_default(),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "client_id": self.app.client_id,
            "client_secret": self.app.client_secret,
            "access_token": self.tokens.access_token,
            "refresh_token": self.tokens.refresh_token,
            "expires_at": self.tokens.expires_at,
            "cloud_id": self.site.cloud_id,
            "server": self.site.server,
            "session_id": self.id,
        })
    }

    /// OAuth calls go through Atlassian's gateway, not the site itself.
    pub fn api_root(&self) -> String {
        format!("{}/ex/jira/{}", api_url(), self.site.cloud_id)
    }

    fn is_fresh(&self) -> bool {
        now() + EXPIRY_MARGIN < self.tokens.expires_at
    }

    /// The access token, renewed and saved first when it is about to expire.
    pub fn access_token(&mut self) -> Result<&str, String> {
        if !self.is_fresh() {
            self.refresh()?;
        }
        Ok(&self.tokens.access_token)
    }

    /// This same login as it is in the config file now.
    fn saved(&self) -> Option<Self> {
        jira::load_session().filter(|s| s.id == self.id)
    }

    fn refresh(&mut self) -> Result<(), String> {
        // Start from the file: another jira process may have refreshed already,
        // which also replaced the refresh token.
        *self = self
            .saved()
            .ok_or("The saved login changed while this command was running. Run it again.")?;
        if self.is_fresh() {
            return Ok(());
        }
        let grant = json!({
            "grant_type": "refresh_token",
            "refresh_token": self.tokens.refresh_token,
        });
        match self.app.request_tokens(grant) {
            Ok(tokens) => {
                // Leave the file alone when auth:login or auth:save replaced
                // the session meanwhile.
                // ponytail: check then write, so a save in that same instant
                // can still lose; a file lock if it ever matters.
                let unchanged = self
                    .saved()
                    .is_some_and(|s| s.tokens.refresh_token == self.tokens.refresh_token);
                self.tokens = tokens;
                if unchanged {
                    jira::save_session(self)?;
                }
            }
            // Lost a race against another refresh.
            Err(e) => {
                *self = self.saved().filter(Self::is_fresh).ok_or_else(|| {
                    format!("Could not renew the Jira session ({e}). If this persists, run \"jira auth:login\" again.")
                })?;
            }
        }
        Ok(())
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn string<'a>(data: &'a Value, key: &str) -> Option<&'a str> {
    data.get(key)
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into()
}

/// Status and decoded body (null when it is not JSON).
fn read(
    response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<(u16, Value), String> {
    let mut response = response.map_err(|e| format!("HTTP request failed: {e}"))?;
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("HTTP request failed: {e}"))?;
    Ok((
        response.status().as_u16(),
        serde_json::from_str(&text).unwrap_or(Value::Null),
    ))
}

impl App {
    /// POST a grant to the token endpoint, with the app's credentials added.
    fn request_tokens(&self, mut grant: Value) -> Result<Tokens, String> {
        let old_refresh_token = string(&grant, "refresh_token")
            .unwrap_or_default()
            .to_string();
        grant["client_id"] = self.client_id.as_str().into();
        grant["client_secret"] = self.client_secret.as_str().into();
        let (status, body) = read(
            agent()
                .post(format!("{}/oauth/token", auth_url()))
                .header("Accept", "application/json")
                .header("Content-Type", "application/json")
                .send(grant.to_string()),
        )?;
        if status >= 400 {
            return Err(string(&body, "error_description")
                .or_else(|| string(&body, "error"))
                .map_or_else(|| format!("HTTP {status}"), str::to_string));
        }
        let refresh_token = string(&body, "refresh_token").unwrap_or(&old_refresh_token);
        match string(&body, "access_token") {
            Some(access_token) if !refresh_token.is_empty() => Ok(Tokens {
                access_token: access_token.into(),
                refresh_token: refresh_token.into(),
                expires_at: now()
                    + body
                        .get("expires_in")
                        .and_then(Value::as_u64)
                        .unwrap_or(3600),
            }),
            _ => Err("Atlassian returned no tokens".into()),
        }
    }

    /// Log in through the browser. `show_url` gets the authorization URL once
    /// the callback listener is ready. Returns the tokens and a session ID.
    pub fn login(
        &self,
        scopes: &str,
        port: u16,
        show_url: impl FnOnce(&str),
    ) -> Result<(Tokens, String), String> {
        let listener = TcpListener::bind(("127.0.0.1", port)).map_err(|e| {
            format!("Could not listen on port {port}: {e}. Pick another one with --port and update the app's callback URL.")
        })?;
        let mut random = [0u8; 32];
        getrandom::fill(&mut random).map_err(|e| e.to_string())?;
        let state: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let redirect_uri = callback_url(port);
        let encode = |v: &str| utf8_percent_encode(v, NON_ALPHANUMERIC).to_string();
        show_url(&format!(
            "{}/authorize?audience=api.atlassian.com&client_id={}&scope={}&redirect_uri={}&state={state}&response_type=code&prompt=consent",
            auth_url(),
            encode(&self.client_id),
            // offline_access is what makes Atlassian return a refresh token.
            encode(&format!("{scopes} offline_access")),
            encode(&redirect_uri),
        ));
        let code = wait_for_code(&listener, &state)?;
        self.request_tokens(json!({
            "grant_type": "authorization_code",
            "code": code,
            "redirect_uri": redirect_uri,
        }))
        .map(|tokens| (tokens, state))
        .map_err(|e| format!("Jira login failed: {e}"))
    }
}

pub fn callback_url(port: u16) -> String {
    format!("http://localhost:{port}/callback")
}

/// The Jira sites the user granted access to.
pub fn sites(tokens: &Tokens) -> Result<Vec<Site>, String> {
    let (status, body) = read(
        agent()
            .get(format!("{}/oauth/token/accessible-resources", api_url()))
            .header("Accept", "application/json")
            .header("Authorization", format!("Bearer {}", tokens.access_token))
            .call(),
    )?;
    let Value::Array(resources) = body else {
        return Err(format!("Could not list your Jira sites: HTTP {status}"));
    };
    let mut sites: Vec<Site> = Vec::new();
    for resource in &resources {
        // A site can show up once per product; only its Jira entry counts.
        let is_jira = resource
            .get("scopes")
            .and_then(Value::as_array)
            .is_some_and(|scopes| {
                scopes
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|s| s.contains("jira"))
            });
        let (Some(id), Some(url)) = (string(resource, "id"), string(resource, "url")) else {
            continue;
        };
        if is_jira && sites.iter().all(|s| s.cloud_id != id) {
            sites.push(Site {
                cloud_id: id.into(),
                server: url.trim_end_matches('/').into(),
            });
        }
    }
    Ok(sites)
}

fn wait_for_code(listener: &TcpListener, state: &str) -> Result<String, String> {
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let start = Instant::now();
    while start.elapsed() < LOGIN_TIMEOUT {
        let Ok((stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        if let Some(result) = handle_callback(stream, state) {
            return result;
        }
    }
    Err("Timed out waiting for the Atlassian authorization. Check that the app's callback URL matches the one shown above.".into())
}

/// None for anything that is not our callback (favicon, idle preconnects, a
/// wrong state).
fn handle_callback(mut stream: TcpStream, state: &str) -> Option<Result<String, String>> {
    stream.set_nonblocking(false).ok()?;
    let timeout = Some(Duration::from_secs(2));
    stream.set_read_timeout(timeout).ok()?;
    stream.set_write_timeout(timeout).ok()?;
    let mut reader = BufReader::new(stream.try_clone().ok()?.take(16 * 1024));
    let mut request = String::new();
    reader.read_line(&mut request).ok()?;
    // Drain the headers: closing with unread data resets the connection.
    let mut header = String::new();
    while reader.read_line(&mut header).is_ok_and(|n| n > 2) {
        header.clear();
    }
    let result = parse_callback(&request, state);
    let (status, message) = match &result {
        Some(Ok(_)) => (
            "200 OK",
            "Authorization received. You can close this tab and return to the terminal.",
        ),
        Some(Err(_)) => (
            "200 OK",
            "Authorization failed. Return to the terminal for details.",
        ),
        None => ("404 Not Found", "Not found."),
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{message}",
        message.len()
    );
    result
}

/// The `code` (or the error) in a `GET /callback?code=...&state=... HTTP/1.1`
/// line, only when it carries the state we generated.
fn parse_callback(request: &str, state: &str) -> Option<Result<String, String>> {
    let (_, query) = request
        .strip_prefix("GET ")?
        .split_whitespace()
        .next()?
        .split_once('?')?;
    let param = |name: &str| {
        query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .find(|(k, v)| *k == name && !v.is_empty())
            .map(|(_, v)| {
                percent_decode_str(&v.replace('+', " "))
                    .decode_utf8_lossy()
                    .into_owned()
            })
    };
    if param("state").as_deref() != Some(state) {
        return None;
    }
    if let Some(code) = param("code") {
        return Some(Ok(code));
    }
    let error = param("error_description").or_else(|| param("error"))?;
    Some(Err(format!("Jira login failed: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_our_callback() {
        let parse = |target: &str| parse_callback(&format!("GET {target} HTTP/1.1\r\n"), "s1");
        assert_eq!(
            parse("/callback?state=s1&code=a%2Fb"),
            Some(Ok("a/b".into()))
        );
        assert_eq!(parse("/callback?code=x&state=other"), None);
        assert_eq!(parse("/callback?code=x"), None);
        assert_eq!(parse("/favicon.ico"), None);
        assert_eq!(
            parse("/callback?state=s1&error=access_denied&error_description=User+said+no"),
            Some(Err("Jira login failed: User said no".into()))
        );
    }
}
