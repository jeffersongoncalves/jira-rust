use mockito::{Matcher, Server};
use serde_json::json;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// A fresh, empty home dir per test.
fn home(test: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("jira-rust-{test}-{n}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A home dir with saved basic-auth credentials pointing at the mock server.
fn logged_in(server: &Server, test: &str) -> PathBuf {
    let dir = home(test);
    std::fs::create_dir_all(dir.join(".jira-cli")).unwrap();
    let config = json!({
        "server": server.url(),
        "username": "user@example.com",
        "api_token": "test-token",
        "auth_type": "basic",
        "project": null,
        "board_id": null,
    });
    std::fs::write(
        dir.join(".jira-cli").join("config.json"),
        config.to_string(),
    )
    .unwrap();
    dir
}

fn jira_stdin(home: &Path, args: &[&str], stdin: &str) -> (i32, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_jira"))
        .args(args)
        .env("HOME", home)
        .env("COLUMNS", "80")
        .env("BROWSER", "jira-rust-test-no-browser")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

fn jira(home: &Path, args: &[&str]) -> (i32, String) {
    jira_stdin(home, args, "")
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!("tests/fixtures/{name}.json")).unwrap()
}

const BASIC: &str = "Basic dXNlckBleGFtcGxlLmNvbTp0ZXN0LXRva2Vu";

#[test]
fn saves_and_shows_credentials() {
    let home = home("auth");
    let (code, out) = jira(&home, &["auth:show"]);
    assert_eq!(code, 1);
    assert!(
        out.contains("  ERROR  No credentials found. Run \"jira auth:save\" first."),
        "{out}"
    );

    let (code, out) = jira(&home, &["auth:save", "-n", "--auth-type=oauth"]);
    assert_eq!(code, 1);
    assert!(out.contains("ERROR  Required."), "{out}");

    let (code, out) = jira(
        &home,
        &[
            "auth:save",
            "-n",
            "--server=https://example.atlassian.net/",
            "--auth-type=nope",
        ],
    );
    assert_eq!(code, 1);
    assert!(
        out.contains("Invalid --auth-type. Use \"basic\" or \"bearer\"."),
        "{out}"
    );

    let (code, out) = jira(
        &home,
        &[
            "auth:save",
            "-n",
            "--server=https://example.atlassian.net/",
            "--username=user@example.com",
            "--token=test-token-12345",
            "--board=7",
        ],
    );
    assert_eq!(code, 0, "{out}");
    let path = home.join(".jira-cli").join("config.json");
    assert!(
        out.contains(&format!("  INFO  Credentials saved to {}.", path.display())),
        "{out}"
    );
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "{\n    \"server\": \"https://example.atlassian.net\",\n    \"username\": \"user@example.com\",\n    \"api_token\": \"test-token-12345\",\n    \"auth_type\": \"basic\",\n    \"project\": null,\n    \"board_id\": 7\n}"
    );

    let (code, out) = jira(&home, &["auth:show"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("| API Token        | ************2345              |"),
        "{out}"
    );
    assert!(out.contains("| Default Board ID | 7 "), "{out}");
    assert!(out.contains("| Default Project  | - "), "{out}");
    assert!(!out.contains("test-token"), "{out}");
}

#[test]
fn needs_credentials_for_api_commands() {
    let home = home("unauth");
    for args in [&["me"][..], &["issue:list"], &["open", "PROJ-1"]] {
        let (code, out) = jira(&home, args);
        assert_eq!(code, 1);
        assert!(
            out.contains("  ERROR  Not authenticated. Run \"jira auth:save\" first."),
            "{out}"
        );
    }
}

#[test]
fn shows_the_current_user_with_basic_auth() {
    let mut server = Server::new();
    let home = logged_in(&server, "me");
    let mock = server
        .mock("GET", "/rest/api/3/myself")
        .match_header("authorization", BASIC)
        .with_body(fixture("user"))
        .create();
    let (code, out) = jira(&home, &["me"]);
    mock.assert();
    assert_eq!(code, 0);
    assert!(out.contains("| Display Name | John Doe"), "{out}");
    assert!(out.contains("| Active       | Yes"), "{out}");
}

#[test]
fn uses_bearer_auth_and_ignores_the_server_path() {
    let mut server = Server::new();
    let home = home("bearer");
    std::fs::create_dir_all(home.join(".jira-cli")).unwrap();
    let config = json!({"server": format!("{}/jira/", server.url()), "username": "u", "api_token": "pat", "auth_type": "bearer"});
    std::fs::write(
        home.join(".jira-cli").join("config.json"),
        config.to_string(),
    )
    .unwrap();
    let mock = server
        .mock("GET", "/rest/api/3/serverInfo")
        .match_header("authorization", "Bearer pat")
        .with_body(fixture("server-info"))
        .create();
    let (code, out) = jira(&home, &["serverinfo"]);
    mock.assert();
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("| Field "), "{out}");
}

#[test]
fn reports_jira_and_auth_errors() {
    let mut server = Server::new();
    let home = logged_in(&server, "errors");
    server
        .mock("GET", "/rest/api/3/issue/PROJ-9")
        .with_status(404)
        .with_body(r#"{"errorMessages":["Issue does not exist"],"errors":{}}"#)
        .create();
    server
        .mock("GET", "/rest/api/3/myself")
        .with_status(401)
        .create();
    let (code, out) = jira(&home, &["issue:view", "PROJ-9"]);
    assert_eq!(code, 1);
    assert!(out.contains("  ERROR  Issue does not exist."), "{out}");
    let (code, out) = jira(&home, &["me"]);
    assert_eq!(code, 1);
    assert!(
        out.contains("ERROR  Authentication failed (HTTP 401). Check your credentials."),
        "{out}"
    );
}

#[test]
fn lists_issues_with_a_built_jql() {
    let mut server = Server::new();
    let home = logged_in(&server, "list");
    let mock = server
        .mock("GET", "/rest/api/3/search/jql")
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded(
                "jql".into(),
                "project = \"PROJ\" AND assignee = currentUser() ORDER BY created DESC".into(),
            ),
            Matcher::UrlEncoded("maxResults".into(), "5".into()),
            Matcher::UrlEncoded(
                "fields".into(),
                "summary,issuetype,status,priority,assignee,updated".into(),
            ),
        ]))
        .with_body(fixture("issues-search"))
        .create();
    let (code, out) = jira(
        &home,
        &[
            "issue:list",
            "--project=PROJ",
            "--assignee",
            "me",
            "--limit=5",
        ],
    );
    mock.assert();
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("| Key "), "{out}");
    assert!(out.contains("| PROJ-1 "), "{out}");
    assert!(out.contains("Unassigned"), "{out}");

    server
        .mock("GET", "/rest/api/3/search/jql")
        .match_query(Matcher::UrlEncoded("jql".into(), "status = x".into()))
        .with_body(r#"{"issues":[]}"#)
        .create();
    let (code, out) = jira(&home, &["iss:lis", "--jql=status = x"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("  INFO  No results found."), "{out}");
}

#[test]
fn views_an_issue_with_comments() {
    let mut server = Server::new();
    let home = logged_in(&server, "view");
    server
        .mock("GET", "/rest/api/3/issue/PROJ-1")
        .with_body(fixture("issue-single"))
        .create();
    server
        .mock("GET", "/rest/api/3/issue/PROJ-1/comment")
        .with_body(fixture("comments"))
        .create();
    let (code, out) = jira(&home, &["issue:view", "PROJ-1", "--comments"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.starts_with("\n  PROJ-1 Fix login bug\n\n+"), "{out}");
    assert!(out.contains("| Labels     | backend, urgent  |"), "{out}");
    assert!(out.contains("| Created    | 2024-01-15 10:30 |"), "{out}");
    assert!(
        out.contains("  INFO  Description.  \n\nUsers cannot login with valid credentials.\n"),
        "{out}"
    );
    assert!(
        out.contains("  John Doe - 2024-01-16 10:00\n  Working on this now.\n"),
        "{out}"
    );
}

#[test]
fn creates_an_issue_from_a_markdown_file() {
    let mut server = Server::new();
    let home = logged_in(&server, "create");
    let file = home.join("desc.md");
    std::fs::write(&file, "### Heading\n\nBody text.\n- one").unwrap();
    let mock = server
        .mock("POST", "/rest/api/3/issue")
        .match_body(Matcher::Json(json!({"fields": {
            "project": {"key": "PROJ"},
            "issuetype": {"name": "Bug"},
            "summary": "Fix login",
            "description": {"type": "doc", "version": 1, "content": [
                {"type": "heading", "attrs": {"level": 3}, "content": [{"type": "text", "text": "Heading"}]},
                {"type": "paragraph", "content": [{"type": "text", "text": "Body text."}]},
                {"type": "bulletList", "content": [{"type": "listItem", "content": [
                    {"type": "paragraph", "content": [{"type": "text", "text": "one"}]}
                ]}]}
            ]},
            "priority": {"name": "High"},
            "labels": ["a", "b"],
            "components": [{"name": "Auth"}]
        }})))
        .with_body(fixture("issue-created"))
        .create();
    let (code, out) = jira(
        &home,
        &[
            "issue:create",
            "--project=PROJ",
            "--type=Bug",
            "--summary=Fix login",
            &format!("--description-file={}", file.display()),
            "--priority=High",
            "--label=a",
            "--label=b",
            "--component=Auth",
        ],
    );
    mock.assert();
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("  INFO  Issue created: PROJ-3."), "{out}");

    let (code, out) = jira(
        &home,
        &[
            "issue:create",
            "-n",
            "--project=PROJ",
            "--summary=x",
            "--description-file=/no/such/file.md",
        ],
    );
    assert_eq!(code, 1);
    assert!(
        out.contains("ERROR  File not found: /no/such/file.md."),
        "{out}"
    );
}

#[test]
fn comments_with_body_stdin_and_marker() {
    let mut server = Server::new();
    let home = logged_in(&server, "comment");
    let plain = server
        .mock("POST", "/rest/api/3/issue/PROJ-1/comment")
        .match_body(Matcher::Json(
            json!({"body": {"type": "doc", "version": 1, "content": [
                {"type": "paragraph", "content": [{"type": "text", "text": "from stdin\n"}]}
            ]}}),
        ))
        .with_body("{}")
        .create();
    let (code, out) = jira_stdin(
        &home,
        &["issue:comment", "PROJ-1", "--body=-"],
        "from stdin\n",
    );
    plain.assert();
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("  INFO  Comment added to PROJ-1."), "{out}");

    let (code, out) = jira(&home, &["issue:comment", "PROJ-1", "--marker=<!-- m -->"]);
    assert_eq!(code, 1);
    assert!(out.contains("ERROR  --marker requires --file."), "{out}");

    server
        .mock("GET", "/rest/api/3/issue/PROJ-1/comment")
        .with_body(
            json!({"comments": [{"id": 10001, "body": {"type": "doc", "content": [
                {"type": "paragraph", "content": [{"type": "text", "text": "<!-- m -->"}]}
            ]}}]})
            .to_string(),
        )
        .create();
    let update = server
        .mock("PUT", "/rest/api/3/issue/PROJ-1/comment/10001")
        .match_body(Matcher::Json(
            json!({"body": {"type": "doc", "version": 1, "content": [
                {"type": "paragraph", "content": [{"type": "text", "text": "<!-- m -->"}]},
                {"type": "paragraph", "content": [{"type": "text", "text": "Body."}]}
            ]}}),
        ))
        .with_body("{}")
        .create();
    let (code, out) = jira_stdin(
        &home,
        &["issue:comment", "PROJ-1", "--file=-", "--marker=<!-- m -->"],
        "Body.",
    );
    update.assert();
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("  INFO  Comment updated on PROJ-1."), "{out}");
}

#[test]
fn moves_an_issue_by_status_name() {
    let mut server = Server::new();
    let home = logged_in(&server, "move");
    server
        .mock("GET", "/rest/api/3/issue/PROJ-1/transitions")
        .with_body(fixture("issue-transitions"))
        .expect(2)
        .create();
    let transition = server
        .mock("POST", "/rest/api/3/issue/PROJ-1/transitions")
        .match_body(Matcher::Json(json!({"transition": {"id": "31"}})))
        .create();
    let (code, out) = jira(&home, &["issue:move", "PROJ-1", "--status=Done"]);
    transition.assert();
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("  INFO  Issue PROJ-1 moved to \"Done\"."),
        "{out}"
    );

    let (code, out) = jira(&home, &["issue:move", "PROJ-1", "--status=Nope"]);
    assert_eq!(code, 1);
    assert!(
        out.contains("Status \"Nope\" not found. Available: To Do, In Progress, Done."),
        "{out}"
    );
}

#[test]
fn deletes_only_when_confirmed() {
    let mut server = Server::new();
    let home = logged_in(&server, "delete");
    let delete = server
        .mock("DELETE", "/rest/api/3/issue/PROJ-1")
        .with_status(204)
        .create();
    let (code, out) = jira(&home, &["issue:delete", "PROJ-1", "-n"]);
    assert_eq!(code, 0);
    assert!(out.contains("  INFO  Cancelled."), "{out}");
    let (code, out) = jira_stdin(&home, &["issue:delete", "PROJ-1"], "yes\n");
    delete.assert();
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("  INFO  Issue PROJ-1 deleted."), "{out}");
}

#[test]
fn assigns_watches_links_and_clones() {
    let mut server = Server::new();
    let home = logged_in(&server, "assign");
    server
        .mock("GET", "/rest/api/3/myself")
        .with_body(fixture("user"))
        .create();
    let assign = server
        .mock("PUT", "/rest/api/3/issue/PROJ-1/assignee")
        .match_body(Matcher::Json(json!({"accountId": "abc123"})))
        .with_status(204)
        .create();
    let unassign = server
        .mock("PUT", "/rest/api/3/issue/PROJ-1/assignee")
        .match_body(Matcher::Json(json!({"accountId": null})))
        .with_status(204)
        .create();
    let watch = server
        .mock("POST", "/rest/api/3/issue/PROJ-1/watchers")
        .match_body(Matcher::Json(json!(["abc123"])))
        .with_status(204)
        .create();
    let link = server
        .mock("POST", "/rest/api/3/issueLink")
        .match_body(Matcher::Json(json!({"type": {"name": "Blocks"}, "inwardIssue": {"key": "PROJ-1"}, "outwardIssue": {"key": "PROJ-2"}})))
        .with_status(201)
        .create();
    server
        .mock("GET", "/rest/api/3/issue/PROJ-1")
        .with_body(fixture("issue-single"))
        .create();
    let clone = server
        .mock("POST", "/rest/api/3/issue")
        .match_body(Matcher::PartialJson(json!({"fields": {
            "project": {"key": "PROJ"},
            "summary": "[Clone] Fix login bug",
            "issuetype": {"id": "10001"},
            "labels": ["backend", "urgent"]
        }})))
        .with_body(fixture("issue-created"))
        .create();

    let user = fixture("user");
    assert!(user.contains("abc123"), "fixture changed: {user}");
    let (code, out) = jira(&home, &["issue:assign", "PROJ-1", "me"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("  INFO  Issue PROJ-1 assigned."), "{out}");
    let (code, out) = jira(&home, &["issue:assign", "PROJ-1"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("  INFO  Issue PROJ-1 unassigned."), "{out}");
    let (code, out) = jira(&home, &["issue:watch", "PROJ-1"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("  INFO  Now watching PROJ-1."), "{out}");
    let (code, out) = jira(&home, &["issue:link", "PROJ-1", "PROJ-2", "--type=Blocks"]);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("  INFO  Linked PROJ-1 -> PROJ-2 (Blocks)."),
        "{out}"
    );
    let (code, out) = jira(&home, &["issue:clone", "PROJ-1"]);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("  INFO  Issue cloned: PROJ-3 (from PROJ-1)."),
        "{out}"
    );
    for m in [assign, unassign, watch, link, clone] {
        m.assert();
    }
}

#[test]
fn edit_without_fields_warns() {
    let server = Server::new();
    let home = logged_in(&server, "edit");
    let (code, out) = jira(&home, &["issue:edit", "PROJ-1"]);
    assert_eq!(code, 1);
    assert!(
        out.contains("  WARN  No fields to update. Use options like --summary, --priority, etc."),
        "{out}"
    );
}

#[test]
fn lists_boards_sprints_projects_releases_epics_and_worklogs() {
    let mut server = Server::new();
    let home = logged_in(&server, "lists");
    server
        .mock("GET", "/rest/agile/1.0/board")
        .match_query(Matcher::UrlEncoded("projectKeyOrId".into(), "PROJ".into()))
        .with_body(fixture("boards"))
        .create();
    server
        .mock("GET", "/rest/agile/1.0/board/1/sprint")
        .match_query(Matcher::UrlEncoded("state".into(), "active".into()))
        .with_body(fixture("sprints"))
        .create();
    server
        .mock("GET", "/rest/api/3/project")
        .with_body(fixture("projects"))
        .create();
    server
        .mock("GET", "/rest/api/3/project/PROJ/versions")
        .with_body(fixture("releases"))
        .create();
    server
        .mock("GET", "/rest/api/3/search/jql")
        .match_query(Matcher::UrlEncoded(
            "jql".into(),
            "project = \"PROJ\" AND issuetype = Epic ORDER BY created DESC".into(),
        ))
        .with_body(fixture("epics"))
        .create();
    server
        .mock("GET", "/rest/api/3/issue/PROJ-1/worklog")
        .with_body(fixture("worklogs"))
        .create();

    let (code, out) = jira(&home, &["board:list", "--project=PROJ"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("| ID | Name "), "{out}");
    let (code, out) = jira(&home, &["sprint:list", "--board=1", "--state=active"]);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("| 1  | Sprint 1 | closed | 2024-01-01 00:00 | 2024-01-14 00:00 | Complete auth module |"),
        "{out}"
    );
    assert!(out.contains("| future | -                | -  "), "{out}");
    let (code, out) = jira(&home, &["project:list"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("| Key "), "{out}");
    let (code, out) = jira(&home, &["release:list", "--project=PROJ"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Released"), "{out}");
    let (code, out) = jira(&home, &["epic:list", "--project=PROJ"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("| Key "), "{out}");
    let (code, out) = jira(&home, &["issue:worklog", "PROJ-1", "--list"]);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("| 10001 | John Doe | 2h         | 2024-01-16 09:00 | Fixed auth issue |"),
        "{out}"
    );

    for (args, message) in [
        (
            &["sprint:list"][..],
            "Board ID is required. Use --board=ID.",
        ),
        (
            &["release:list"],
            "Project key is required. Use --project=KEY.",
        ),
        (
            &["epic:list"],
            "Project key is required. Use --project=KEY.",
        ),
    ] {
        let (code, out) = jira(&home, args);
        assert_eq!(code, 1);
        assert!(out.contains(message), "{out}");
    }
}

#[test]
fn adds_to_epics_and_sprints() {
    let mut server = Server::new();
    let home = logged_in(&server, "add");
    let epic = server
        .mock("POST", "/rest/agile/1.0/epic/PROJ-100/issue")
        .match_body(Matcher::Json(json!({"issues": ["PROJ-1", "PROJ-2"]})))
        .with_status(204)
        .create();
    let sprint = server
        .mock("POST", "/rest/agile/1.0/sprint/5/issue")
        .match_body(Matcher::Json(json!({"issues": ["PROJ-1"]})))
        .with_status(204)
        .create();
    let close = server
        .mock("POST", "/rest/agile/1.0/sprint/5")
        .match_body(Matcher::Json(json!({"state": "closed"})))
        .create();
    let (code, out) = jira(&home, &["epic:add", "PROJ-100", "PROJ-1", "PROJ-2"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Added 2 issue(s) to epic PROJ-100."), "{out}");
    let (code, out) = jira(&home, &["sprint:add", "5", "PROJ-1"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Added 1 issue(s) to sprint 5."), "{out}");
    let (code, out) = jira(&home, &["sprint:close", "5", "--force"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("  INFO  Sprint 5 closed."), "{out}");
    for m in [epic, sprint, close] {
        m.assert();
    }
}

#[test]
fn opens_issues_and_projects() {
    let server = Server::new();
    let home = logged_in(&server, "open");
    let (code, out) = jira(&home, &["open", "PROJ-1"]);
    assert_eq!(code, 0);
    assert!(
        out.contains(&format!("  INFO  Opening {}/browse/PROJ-1.", server.url())),
        "{out}"
    );
    let (_, out) = jira(&home, &["open", "PROJ"]);
    assert!(
        out.contains(&format!(
            "Opening {}/jira/software/projects/PROJ/board.",
            server.url()
        )),
        "{out}"
    );
}
