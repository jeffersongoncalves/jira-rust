mod jira;
mod oauth;
mod out;
mod prompt;

use clap::{CommandFactory, Parser, Subcommand};
use jira::{Client, Credentials, agile, rest};
use out::Out;
use prompt::Prompt;
use serde_json::{Map, Value, json};
use std::io::Read;
use std::process::ExitCode;

const REPO_OWNER: &str = "jeffersongoncalves";
const REPO_NAME: &str = "jira-rust";

/// A Jira Cloud CLI: issues, epics, sprints, boards, projects and releases.
#[derive(Parser)]
#[command(name = "jira", version)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    /// Do not ask any interactive question
    #[arg(short = 'n', long, global = true)]
    no_interaction: bool,
    /// Force ANSI output
    #[arg(long, global = true, hide = true)]
    ansi: bool,
    /// Disable ANSI output
    #[arg(long, global = true, hide = true)]
    no_ansi: bool,
    /// Saved login to use (default: $JIRA_PROFILE, else the one from auth:use)
    #[arg(long, global = true, value_name = "NAME", value_parser = clap::builder::NonEmptyStringValueParser::new())]
    profile: Option<String>,
}

#[derive(Subcommand)]
enum Command {
    /// Show current authenticated user
    Me,
    /// Open issue or project in the browser
    Open {
        /// Issue key or project key (e.g. PROJ-123 or PROJ)
        key: Option<String>,
    },
    /// Update the jira CLI to the latest version
    SelfUpdate {
        /// Only check for updates without installing
        #[arg(long)]
        check: bool,
    },
    /// Show Jira server information
    Serverinfo,
    /// List the saved logins
    #[command(name = "auth:list")]
    AuthList,
    /// Choose the login commands use by default
    #[command(name = "auth:use")]
    AuthUse {
        /// Profile name (see auth:list)
        name: String,
    },
    /// Delete a saved login from this computer
    #[command(name = "auth:remove")]
    AuthRemove {
        /// Profile name (see auth:list)
        name: String,
        /// Skip confirmation
        #[arg(long)]
        force: bool,
    },
    /// Log in through the browser with your own Atlassian OAuth 2.0 app
    #[command(name = "auth:login")]
    AuthLogin {
        /// Client ID of the app (default: the saved one)
        #[arg(long)]
        client_id: Option<String>,
        /// Secret of the app (default: the saved one)
        #[arg(long)]
        client_secret: Option<String>,
        /// Jira site to use when you granted access to several
        #[arg(long)]
        server: Option<String>,
        /// Local port of the app's callback URL
        #[arg(long, default_value_t = 8977)]
        port: u16,
        /// Scopes to request, space separated
        #[arg(long, default_value = oauth::SCOPES)]
        scopes: String,
        /// Only print the authorization URL
        #[arg(long)]
        no_browser: bool,
    },
    /// Save Jira Cloud credentials
    #[command(name = "auth:save")]
    AuthSave {
        /// Jira server URL (e.g. https://your-domain.atlassian.net)
        #[arg(long)]
        server: Option<String>,
        /// Authentication type (basic or bearer)
        #[arg(long)]
        auth_type: Option<String>,
        /// Email address (basic) or username (bearer)
        #[arg(long)]
        username: Option<String>,
        /// API token or personal access token
        #[arg(long)]
        token: Option<String>,
        /// Default project key
        #[arg(long)]
        project: Option<String>,
        /// Default board ID
        #[arg(long)]
        board: Option<String>,
    },
    /// Show saved Jira credentials
    #[command(name = "auth:show")]
    AuthShow,
    /// List boards
    #[command(name = "board:list")]
    BoardList {
        /// Filter by project key
        #[arg(long)]
        project: Option<String>,
    },
    /// Add issues to an epic
    #[command(name = "epic:add")]
    EpicAdd {
        /// Epic key (e.g. PROJ-100)
        epic: String,
        /// Issue keys to add
        #[arg(required = true)]
        issues: Vec<String>,
    },
    /// Create a new epic
    #[command(name = "epic:create")]
    EpicCreate {
        /// Project key
        #[arg(long)]
        project: Option<String>,
        /// Epic summary
        #[arg(long)]
        summary: Option<String>,
        /// Epic description
        #[arg(long)]
        description: Option<String>,
    },
    /// List epics in a project
    #[command(name = "epic:list")]
    EpicList {
        /// Project key
        #[arg(long)]
        project: Option<String>,
    },
    /// Remove issues from their epic
    #[command(name = "epic:remove")]
    EpicRemove {
        /// Issue keys to remove from their epic
        #[arg(required = true)]
        issues: Vec<String>,
    },
    /// Assign issue to a user
    #[command(name = "issue:assign")]
    IssueAssign {
        /// Issue key (e.g. PROJ-123)
        key: String,
        /// Assignee (use "me" for yourself, or account ID, empty to unassign)
        user: Option<String>,
    },
    /// Clone (duplicate) an issue
    #[command(name = "issue:clone")]
    IssueClone {
        /// Issue key to clone (e.g. PROJ-123)
        key: String,
    },
    /// Add a comment to an issue
    #[command(name = "issue:comment")]
    IssueComment {
        /// Issue key (e.g. PROJ-123)
        key: String,
        /// Comment body (use - to read from stdin)
        #[arg(long)]
        body: Option<String>,
        /// Read comment body from a markdown file (- for stdin); supports #/##/### headings and - bullet lists
        #[arg(long)]
        file: Option<String>,
        /// Idempotency marker; re-running with the same marker edits the existing comment instead of creating a new one (requires --file)
        #[arg(long)]
        marker: Option<String>,
    },
    /// Create a new issue
    #[command(name = "issue:create")]
    IssueCreate {
        /// Project key
        #[arg(long)]
        project: Option<String>,
        /// Issue type (Bug, Story, Task, etc.)
        #[arg(long = "type")]
        kind: Option<String>,
        /// Issue summary
        #[arg(long)]
        summary: Option<String>,
        /// Issue description (use - to read from stdin)
        #[arg(long)]
        description: Option<String>,
        /// Read description from a markdown file (- for stdin); supports #/##/### headings and - bullet lists
        #[arg(long)]
        description_file: Option<String>,
        /// Issue priority
        #[arg(long)]
        priority: Option<String>,
        /// Assignee account ID
        #[arg(long)]
        assignee: Option<String>,
        /// Labels
        #[arg(long)]
        label: Vec<String>,
        /// Components
        #[arg(long)]
        component: Vec<String>,
    },
    /// Delete an issue
    #[command(name = "issue:delete")]
    IssueDelete {
        /// Issue key (e.g. PROJ-123)
        key: String,
        /// Skip confirmation
        #[arg(long)]
        force: bool,
    },
    /// Edit an existing issue
    #[command(name = "issue:edit")]
    IssueEdit {
        /// Issue key (e.g. PROJ-123)
        key: String,
        /// New summary
        #[arg(long)]
        summary: Option<String>,
        /// New description (use - to read from stdin)
        #[arg(long)]
        description: Option<String>,
        /// Read new description from a markdown file (- for stdin); supports #/##/### headings and - bullet lists
        #[arg(long)]
        description_file: Option<String>,
        /// New priority
        #[arg(long)]
        priority: Option<String>,
        /// New assignee account ID
        #[arg(long)]
        assignee: Option<String>,
        /// Replace labels
        #[arg(long)]
        label: Vec<String>,
        /// Replace components
        #[arg(long)]
        component: Vec<String>,
    },
    /// Link two issues together
    #[command(name = "issue:link")]
    IssueLink {
        /// Inward issue key (e.g. PROJ-123)
        inward: String,
        /// Outward issue key (e.g. PROJ-456)
        outward: String,
        /// Link type name
        #[arg(long = "type")]
        kind: Option<String>,
    },
    /// List or search issues using JQL
    #[command(name = "issue:list")]
    IssueList {
        /// Project key
        #[arg(long)]
        project: Option<String>,
        /// Filter by issue type (Bug, Story, Task, etc.)
        #[arg(long = "type")]
        kind: Option<String>,
        /// Filter by status
        #[arg(long)]
        status: Option<String>,
        /// Filter by priority
        #[arg(long)]
        priority: Option<String>,
        /// Filter by assignee
        #[arg(long)]
        assignee: Option<String>,
        /// Filter by reporter
        #[arg(long)]
        reporter: Option<String>,
        /// Filter by label
        #[arg(long)]
        label: Option<String>,
        /// Custom JQL query (overrides other filters)
        #[arg(long)]
        jql: Option<String>,
        /// Max results
        #[arg(long, default_value = "20")]
        limit: String,
    },
    /// Transition issue to a new status
    #[command(name = "issue:move")]
    IssueMove {
        /// Issue key (e.g. PROJ-123)
        key: String,
        /// Target status name
        #[arg(long)]
        status: Option<String>,
    },
    /// Remove a link between issues
    #[command(name = "issue:unlink")]
    IssueUnlink {
        /// Issue link ID
        #[arg(value_name = "linkId")]
        link_id: String,
    },
    /// View issue details
    #[command(name = "issue:view")]
    IssueView {
        /// Issue key (e.g. PROJ-123)
        key: String,
        /// Show comments
        #[arg(long)]
        comments: bool,
    },
    /// Watch an issue (add yourself as watcher)
    #[command(name = "issue:watch")]
    IssueWatch {
        /// Issue key (e.g. PROJ-123)
        key: String,
    },
    /// Add a worklog entry or list worklogs
    #[command(name = "issue:worklog")]
    IssueWorklog {
        /// Issue key (e.g. PROJ-123)
        key: String,
        /// Time spent (e.g. 2h, 30m, 1d)
        #[arg(long)]
        time: Option<String>,
        /// Worklog comment
        #[arg(long)]
        comment: Option<String>,
        /// List existing worklogs instead of adding
        #[arg(long)]
        list: bool,
    },
    /// List accessible projects
    #[command(name = "project:list")]
    ProjectList,
    /// List project releases/versions
    #[command(name = "release:list")]
    ReleaseList {
        /// Project key
        #[arg(long)]
        project: Option<String>,
    },
    /// Add issues to a sprint
    #[command(name = "sprint:add")]
    SprintAdd {
        /// Sprint ID
        sprint: String,
        /// Issue keys to add
        #[arg(required = true)]
        issues: Vec<String>,
    },
    /// Close/complete a sprint
    #[command(name = "sprint:close")]
    SprintClose {
        /// Sprint ID
        sprint: String,
        /// Skip confirmation
        #[arg(long)]
        force: bool,
    },
    /// List sprints for a board
    #[command(name = "sprint:list")]
    SprintList {
        /// Board ID
        #[arg(long)]
        board: Option<String>,
        /// Filter by state (active, closed, future)
        #[arg(long)]
        state: Option<String>,
    },
}

/// A command's outcome: Ok(false) is a handled failure (message already
/// printed), Err is an error message the caller prints (handleJiraErrors).
type Outcome = Result<bool, String>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let cli = match Cli::try_parse_from(expand_command(args)) {
        Ok(cli) => cli,
        Err(e) => {
            let _ = e.print();
            // Like Symfony Console: usage errors exit 1, help/version exit 0.
            return ExitCode::from(u8::from(e.use_stderr()));
        }
    };
    let force_color = match (cli.ansi, cli.no_ansi) {
        (_, true) => Some(false),
        (true, _) => Some(true),
        _ => None,
    };
    let out = Out::new(force_color);
    let Some(command) = cli.command else {
        let _ = Cli::command().print_help();
        return ExitCode::SUCCESS;
    };
    let prompt = Prompt {
        interactive: !cli.no_interaction,
    };
    match jira::select_profile(cli.profile).and_then(|()| run(&out, &prompt, command)) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            out.error(&e);
            ExitCode::FAILURE
        }
    }
}

fn run(out: &Out, prompt: &Prompt, command: Command) -> Outcome {
    match command {
        Command::Me => {
            let client = Client::new()?;
            let user = client.get(&rest("myself"), &[])?;
            out.table(
                &["Field", "Value"],
                &[
                    row(&["Account ID", &or(&user, "accountId", "-")]),
                    row(&["Display Name", &or(&user, "displayName", "-")]),
                    row(&["Email", &or(&user, "emailAddress", "-")]),
                    row(&["Active", yes_no(get(&user, "active"))]),
                    row(&["Timezone", &or(&user, "timeZone", "-")]),
                ],
            );
            Ok(true)
        }
        Command::Open { key } => open(out, key),
        Command::SelfUpdate { check } => Ok(self_update(out, check)),
        Command::Serverinfo => {
            let client = Client::new()?;
            let info = client.get(&rest("serverInfo"), &[])?;
            let rows: Vec<Vec<String>> = [
                ("Base URL", "baseUrl"),
                ("Version", "version"),
                ("Build Number", "buildNumber"),
                ("Build Date", "buildDate"),
                ("Server Title", "serverTitle"),
                ("Deployment Type", "deploymentType"),
            ]
            .iter()
            .map(|(label, key)| row(&[label, &or(&info, key, "-")]))
            .collect();
            out.table(&["Field", "Value"], &rows);
            Ok(true)
        }
        Command::AuthList => {
            let rows: Vec<_> = jira::profiles()
                .iter()
                .map(|(name, c)| {
                    let mark = if name == jira::profile() { "*" } else { "" };
                    row(&[mark, name, &c.server, c.auth_type()])
                })
                .collect();
            render_table(out, &["", "Profile", "Server", "Auth Type"], &rows);
            Ok(true)
        }
        Command::AuthUse { name } => {
            if !jira::profiles().iter().any(|(n, _)| *n == name) {
                return Err(jira::no_such_profile(&name));
            }
            jira::activate_profile(&name)?;
            out.info(&format!("Now using profile {name}"));
            if let Some(other) = std::env::var("JIRA_PROFILE")
                .ok()
                .filter(|p| !p.is_empty() && *p != name)
            {
                out.info(&format!("JIRA_PROFILE={other} still wins in this terminal"));
            }
            Ok(true)
        }
        Command::AuthRemove { name, force } => {
            if !jira::profiles().iter().any(|(n, _)| *n == name) {
                return Err(jira::no_such_profile(&name));
            }
            if !force && !prompt.confirm(&format!("Delete the saved login {name}?"), false) {
                out.info("Cancelled.");
                return Ok(true);
            }
            jira::remove_profile(&name)?;
            out.info(&format!("Profile {name} deleted"));
            Ok(true)
        }
        Command::AuthLogin {
            client_id,
            client_secret,
            server,
            port,
            scopes,
            no_browser,
        } => auth_login(
            out,
            prompt,
            [client_id, client_secret, server],
            port,
            &scopes,
            no_browser,
        ),
        Command::AuthSave {
            server,
            auth_type,
            username,
            token,
            project,
            board,
        } => auth_save(
            out,
            prompt,
            [server, auth_type, username, token, project, board],
        ),
        Command::AuthShow => {
            let Some(c) = Credentials::load() else {
                out.error(&match jira::profile() {
                    jira::DEFAULT_PROFILE => {
                        "No credentials found. Run \"jira auth:login\" or \"jira auth:save\" first."
                            .into()
                    }
                    name => jira::no_such_profile(name),
                });
                return Ok(false);
            };
            if let Some(session) = &c.oauth {
                out.table(
                    &["Key", "Value"],
                    &[
                        row(&["Profile", jira::profile()]),
                        row(&["Server", &c.server]),
                        row(&["Auth Type", c.auth_type()]),
                        row(&["Client ID", &session.app.client_id]),
                    ],
                );
                return Ok(true);
            }
            let len = c.api_token.len();
            let masked = format!(
                "{}{}",
                "*".repeat(len.saturating_sub(4)),
                c.api_token
                    .get(len.saturating_sub(4)..)
                    .unwrap_or(&c.api_token)
            );
            out.table(
                &["Key", "Value"],
                &[
                    row(&["Profile", jira::profile()]),
                    row(&["Server", &c.server]),
                    row(&["Username", &c.username]),
                    row(&["API Token", &masked]),
                    row(&["Auth Type", c.auth_type()]),
                    row(&["Default Project", c.project.as_deref().unwrap_or("-")]),
                    row(&[
                        "Default Board ID",
                        &c.board_id.map_or("-".into(), |b| b.to_string()),
                    ]),
                ],
            );
            Ok(true)
        }
        Command::BoardList { project } => {
            let client = Client::new()?;
            let query = project.map(|p| ("projectKeyOrId", p));
            let response = client.get(&agile("board"), query.as_slice())?;
            let rows = list(&response, "values", |b| {
                vec![or(b, "id", ""), or(b, "name", ""), or(b, "type", "Unknown")]
            });
            render_table(out, &["ID", "Name", "Type"], &rows);
            Ok(true)
        }
        Command::EpicAdd { epic, issues } => {
            let client = Client::new()?;
            client.post(
                &agile(&format!("epic/{epic}/issue")),
                &json!({"issues": issues}),
            )?;
            out.info(&format!("Added {} issue(s) to epic {epic}.", issues.len()));
            Ok(true)
        }
        Command::EpicCreate {
            project,
            summary,
            description,
        } => {
            let client = Client::new()?;
            let project = or_prompt(project, || prompt.text("Project key", true))?;
            let summary = or_prompt(summary, || prompt.text("Epic summary", true))?;
            let description = or_prompt(description, || {
                prompt.textarea("Description (optional)", false)
            })?;
            let mut fields = json!({
                "project": {"key": project},
                "summary": summary,
                "issuetype": {"name": "Epic"},
            });
            if truthy(&description) {
                fields["description"] = jira::doc(vec![jira::paragraph(&description)]);
            }
            let response = client.post(&rest("issue"), &json!({"fields": fields}))?;
            out.info(&format!("Epic created: {}", or(&response, "key", "")));
            Ok(true)
        }
        Command::EpicList { project } => {
            let client = Client::new()?;
            let Some(project) = project.filter(|p| truthy(p)) else {
                out.error("Project key is required. Use --project=KEY");
                return Ok(false);
            };
            // ponytail: /search/jql, the replacement Atlassian made for the removed /search the PHP version called.
            let response = client.get(
                &rest("search/jql"),
                &[
                    (
                        "jql",
                        format!(
                            "project = \"{project}\" AND issuetype = Epic ORDER BY created DESC"
                        ),
                    ),
                    (
                        "fields",
                        "summary,status,customfield_10011,resolution".into(),
                    ),
                ],
            )?;
            let rows = list(&response, "issues", |e| {
                let fields = get(e, "fields").unwrap_or(&Value::Null);
                let name = get(fields, "customfield_10011")
                    .or_else(|| get(fields, "summary"))
                    .map(text)
                    .unwrap_or_default();
                let status = nested(fields, &["status", "name"]).unwrap_or("Unknown".into());
                vec![
                    or(e, "key", ""),
                    cut(&name, 50),
                    colorize(&status, state_color(&status)),
                    if get(fields, "resolution").is_some() {
                        "<fg=green>Yes</>".into()
                    } else {
                        "No".into()
                    },
                ]
            });
            render_table(out, &["Key", "Name", "Status", "Done"], &rows);
            Ok(true)
        }
        Command::EpicRemove { issues } => {
            let client = Client::new()?;
            client.post(&agile("epic/none/issue"), &json!({"issues": issues}))?;
            out.info(&format!(
                "Removed {} issue(s) from their epic.",
                issues.len()
            ));
            Ok(true)
        }
        Command::IssueAssign { key, user } => {
            let client = Client::new()?;
            let path = rest(&format!("issue/{key}/assignee"));
            let Some(user) = user.filter(|u| !u.is_empty()) else {
                client.put(&path, &json!({"accountId": null}))?;
                out.info(&format!("Issue {key} unassigned."));
                return Ok(true);
            };
            let account = if user == "me" {
                account_id(&client)?
            } else {
                Value::from(user)
            };
            client.put(&path, &json!({"accountId": account}))?;
            out.info(&format!("Issue {key} assigned."));
            Ok(true)
        }
        Command::IssueClone { key } => {
            let client = Client::new()?;
            let original = client.get(&rest(&format!("issue/{key}")), &[])?;
            let fields = get(&original, "fields").cloned().unwrap_or(Value::Null);
            let mut new_fields = json!({
                "project": {"key": nested(&fields, &["project", "key"]).unwrap_or_default()},
                "summary": format!("[Clone] {}", or(&fields, "summary", "")),
                "issuetype": {"id": nested(&fields, &["issuetype", "id"]).unwrap_or_default()},
            });
            if let Some(id) = get(&fields, "priority").and_then(|p| get(p, "id")) {
                new_fields["priority"] = json!({"id": id});
            }
            for key in ["labels", "description"] {
                if let Some(value) = get(&fields, key) {
                    new_fields[key] = value.clone();
                }
            }
            let response = client.post(&rest("issue"), &json!({"fields": new_fields}))?;
            out.info(&format!(
                "Issue cloned: {} (from {key})",
                or(&response, "key", "")
            ));
            Ok(true)
        }
        Command::IssueComment {
            key,
            body,
            file,
            marker,
        } => issue_comment(out, prompt, &key, body, file, marker),
        Command::IssueCreate {
            project,
            kind,
            summary,
            description,
            description_file,
            priority,
            assignee,
            label,
            component,
        } => {
            let client = Client::new()?;
            let project = or_prompt(project, || prompt.text("Project key", true))?;
            let kind = or_prompt(kind, || {
                let types = ["Bug", "Story", "Task", "Sub-task"].map(|t| (t.into(), t.into()));
                prompt.select("Issue type", &types, Some("Task"))
            })?;
            let summary = or_prompt(summary, || prompt.text("Summary", true))?;
            let mut fields = Map::new();
            fields.insert("project".into(), json!({"key": project}));
            fields.insert("issuetype".into(), json!({"name": kind}));
            fields.insert("summary".into(), summary.into());
            if let Some(file) = description_file.filter(|f| truthy(f)) {
                let Some(markdown) = read_text_source(&file) else {
                    out.error(&format!("File not found: {file}"));
                    return Ok(false);
                };
                fields.insert(
                    "description".into(),
                    jira::doc(jira::from_markdown(&markdown)),
                );
            } else {
                let description = stdin_dash(description);
                let description = or_prompt(description, || {
                    prompt.textarea("Description (optional)", false)
                })?;
                if truthy(&description) {
                    fields.insert(
                        "description".into(),
                        jira::doc(vec![jira::paragraph(&description)]),
                    );
                }
            }
            common_fields(&mut fields, priority, assignee, label, component);
            let response = client.post(&rest("issue"), &json!({"fields": fields}))?;
            out.info(&format!("Issue created: {}", or(&response, "key", "")));
            Ok(true)
        }
        Command::IssueDelete { key, force } => {
            let client = Client::new()?;
            if !force && !prompt.confirm(&format!("Are you sure you want to delete {key}?"), false)
            {
                out.info("Cancelled.");
                return Ok(true);
            }
            client.delete(&rest(&format!("issue/{key}")))?;
            out.info(&format!("Issue {key} deleted."));
            Ok(true)
        }
        Command::IssueEdit {
            key,
            summary,
            description,
            description_file,
            priority,
            assignee,
            label,
            component,
        } => {
            let client = Client::new()?;
            let mut fields = Map::new();
            if let Some(summary) = summary.filter(|s| truthy(s)) {
                fields.insert("summary".into(), summary.into());
            }
            if let Some(file) = description_file.filter(|f| truthy(f)) {
                let Some(markdown) = read_text_source(&file) else {
                    out.error(&format!("File not found: {file}"));
                    return Ok(false);
                };
                fields.insert(
                    "description".into(),
                    jira::doc(jira::from_markdown(&markdown)),
                );
            } else if let Some(description) = description.filter(|d| truthy(d)) {
                let description = stdin_dash(Some(description)).unwrap_or_default();
                fields.insert(
                    "description".into(),
                    jira::doc(vec![jira::paragraph(&description)]),
                );
            }
            common_fields(&mut fields, priority, assignee, label, component);
            if fields.is_empty() {
                out.warn("No fields to update. Use options like --summary, --priority, etc.");
                return Ok(false);
            }
            client.put(&rest(&format!("issue/{key}")), &json!({"fields": fields}))?;
            out.info(&format!("Issue {key} updated."));
            Ok(true)
        }
        Command::IssueLink {
            inward,
            outward,
            kind,
        } => {
            let client = Client::new()?;
            let kind = match kind {
                Some(kind) => kind,
                None => {
                    let response = client.get(&rest("issueLinkType"), &[])?;
                    let options: Vec<(String, String)> = items(&response, "issueLinkTypes")
                        .into_iter()
                        .map(|lt| {
                            let name = or(lt, "name", "");
                            let label = format!(
                                "{name} ({} / {})",
                                or(lt, "inward", ""),
                                or(lt, "outward", "")
                            );
                            (name, label)
                        })
                        .collect();
                    if options.is_empty() {
                        out.error("No link types available.");
                        return Ok(false);
                    }
                    prompt.select("Link type", &options, None)?
                }
            };
            client.post(
                &rest("issueLink"),
                &json!({
                    "type": {"name": kind},
                    "inwardIssue": {"key": inward},
                    "outwardIssue": {"key": outward},
                }),
            )?;
            out.info(&format!("Linked {inward} -> {outward} ({kind})."));
            Ok(true)
        }
        Command::IssueList {
            project,
            kind,
            status,
            priority,
            assignee,
            reporter,
            label,
            jql,
            limit,
        } => {
            let client = Client::new()?;
            let jql = jql.unwrap_or_else(|| {
                build_jql(project, kind, status, priority, assignee, reporter, label)
            });
            let response = client.get(
                &rest("search/jql"),
                &[
                    ("jql", jql),
                    ("maxResults", php_int(&limit).to_string()),
                    (
                        "fields",
                        "summary,issuetype,status,priority,assignee,updated".into(),
                    ),
                ],
            )?;
            let rows = list(&response, "issues", |issue| {
                let fields = get(issue, "fields").unwrap_or(&Value::Null);
                let kind = nested(fields, &["issuetype", "name"]).unwrap_or("Unknown".into());
                let status = nested(fields, &["status", "name"]).unwrap_or("Unknown".into());
                vec![
                    or(issue, "key", ""),
                    colorize(&kind, state_color(&kind)),
                    colorize(&status, state_color(&status)),
                    nested(fields, &["priority", "name"]).unwrap_or("-".into()),
                    cut(&or(fields, "summary", ""), 50),
                    nested(fields, &["assignee", "displayName"]).unwrap_or("Unassigned".into()),
                    format_date(get(fields, "updated").map(text).as_deref()),
                ]
            });
            render_table(
                out,
                &[
                    "Key", "Type", "Status", "Priority", "Summary", "Assignee", "Updated",
                ],
                &rows,
            );
            Ok(true)
        }
        Command::IssueMove { key, status } => {
            let client = Client::new()?;
            let response = client.get(&rest(&format!("issue/{key}/transitions")), &[])?;
            let options: Vec<(String, String)> = items(&response, "transitions")
                .into_iter()
                .map(|t| (or(t, "id", ""), or(t, "name", "")))
                .collect();
            if options.is_empty() {
                out.warn("No available transitions for this issue.");
                return Ok(false);
            }
            let id = match status {
                Some(target) => match options.iter().find(|(_, name)| *name == target) {
                    Some((id, _)) => id.clone(),
                    None => {
                        let names: Vec<&str> = options.iter().map(|(_, n)| n.as_str()).collect();
                        out.error(&format!(
                            "Status \"{target}\" not found. Available: {}",
                            names.join(", ")
                        ));
                        return Ok(false);
                    }
                },
                None => prompt.select("Select target status", &options, None)?,
            };
            client.post(
                &rest(&format!("issue/{key}/transitions")),
                &json!({"transition": {"id": id}}),
            )?;
            let name = options
                .iter()
                .find(|(i, _)| *i == id)
                .map(|(_, n)| n.as_str())
                .unwrap_or_default();
            out.info(&format!("Issue {key} moved to \"{name}\"."));
            Ok(true)
        }
        Command::IssueUnlink { link_id } => {
            let client = Client::new()?;
            client.delete(&rest(&format!("issueLink/{link_id}")))?;
            out.info(&format!("Link {link_id} removed."));
            Ok(true)
        }
        Command::IssueView { key, comments } => issue_view(out, &key, comments),
        Command::IssueWatch { key } => {
            let client = Client::new()?;
            let account = account_id(&client)?;
            client.post(&rest(&format!("issue/{key}/watchers")), &json!([account]))?;
            out.info(&format!("Now watching {key}."));
            Ok(true)
        }
        Command::IssueWorklog {
            key,
            time,
            comment,
            list: list_only,
        } => {
            let client = Client::new()?;
            let path = rest(&format!("issue/{key}/worklog"));
            if list_only {
                let response = client.get(&path, &[])?;
                let rows = list(&response, "worklogs", |w| {
                    let comment = match get(w, "comment") {
                        Some(c @ Value::Object(_)) => jira::adf_text(c, false),
                        Some(c) => text(c),
                        None => "-".into(),
                    };
                    vec![
                        or(w, "id", ""),
                        nested(w, &["author", "displayName"]).unwrap_or("Unknown".into()),
                        or(w, "timeSpent", "0m"),
                        format_date(get(w, "started").map(text).as_deref()),
                        cut(&comment, 40),
                    ]
                });
                render_table(
                    out,
                    &["ID", "Author", "Time Spent", "Started", "Comment"],
                    &rows,
                );
                return Ok(true);
            }
            let time = or_prompt(time, || prompt.text("Time spent (e.g. 2h, 30m, 1d)", true))?;
            let mut data = json!({"timeSpent": time});
            if let Some(comment) = comment {
                data["comment"] = jira::doc(vec![jira::paragraph(&comment)]);
            }
            client.post(&path, &data)?;
            out.info(&format!("Worklog added to {key}: {time}"));
            Ok(true)
        }
        Command::ProjectList => {
            let client = Client::new()?;
            let response = client.get(&rest("project"), &[])?;
            let rows: Vec<Vec<String>> = entries(&response)
                .into_iter()
                .map(|p| {
                    vec![
                        or(p, "key", ""),
                        or(p, "name", ""),
                        nested(p, &["lead", "displayName"]).unwrap_or("-".into()),
                        or(p, "projectTypeKey", "-"),
                    ]
                })
                .collect();
            render_table(out, &["Key", "Name", "Lead", "Type"], &rows);
            Ok(true)
        }
        Command::ReleaseList { project } => {
            let client = Client::new()?;
            let Some(project) = project.filter(|p| truthy(p)) else {
                out.error("Project key is required. Use --project=KEY");
                return Ok(false);
            };
            let response = client.get(&rest(&format!("project/{project}/versions")), &[])?;
            let rows: Vec<Vec<String>> = entries(&response)
                .into_iter()
                .map(|r| {
                    let released = get(r, "released").is_some_and(|v| !php_empty(v));
                    vec![
                        php_int(&or(r, "id", "")).to_string(),
                        or(r, "name", ""),
                        if released {
                            "<fg=green>Released</>".into()
                        } else {
                            "<fg=yellow>Unreleased</>".into()
                        },
                        or(r, "releaseDate", "-"),
                        cut(&or(r, "description", "-"), 40),
                    ]
                })
                .collect();
            render_table(out, &["ID", "Name", "Status", "Date", "Description"], &rows);
            Ok(true)
        }
        Command::SprintAdd { sprint, issues } => {
            let client = Client::new()?;
            let id = php_int(&sprint);
            client.post(
                &agile(&format!("sprint/{id}/issue")),
                &json!({"issues": issues}),
            )?;
            out.info(&format!("Added {} issue(s) to sprint {id}.", issues.len()));
            Ok(true)
        }
        Command::SprintClose { sprint, force } => {
            let client = Client::new()?;
            let id = php_int(&sprint);
            if !force
                && !prompt.confirm(
                    &format!("Are you sure you want to close sprint {id}?"),
                    false,
                )
            {
                out.info("Cancelled.");
                return Ok(true);
            }
            client.post(&agile(&format!("sprint/{id}")), &json!({"state": "closed"}))?;
            out.info(&format!("Sprint {id} closed."));
            Ok(true)
        }
        Command::SprintList { board, state } => {
            let client = Client::new()?;
            let Some(board) = board.filter(|b| truthy(b)) else {
                out.error("Board ID is required. Use --board=ID");
                return Ok(false);
            };
            let query = state.map(|s| ("state", s));
            let response = client.get(
                &agile(&format!("board/{}/sprint", php_int(&board))),
                query.as_slice(),
            )?;
            let rows = list(&response, "values", |s| {
                let state = or(s, "state", "");
                let color = match state.as_str() {
                    "future" => "blue",
                    "active" => "green",
                    _ => "gray",
                };
                vec![
                    or(s, "id", ""),
                    or(s, "name", ""),
                    colorize(&state, color),
                    format_date(get(s, "startDate").map(text).as_deref()),
                    format_date(get(s, "endDate").map(text).as_deref()),
                    cut(&or(s, "goal", "-"), 30),
                ]
            });
            render_table(out, &["ID", "Name", "State", "Start", "End", "Goal"], &rows);
            Ok(true)
        }
    }
}

/// Symfony-style command abbreviations: `jira i:l`, `jira serv`, ...
fn expand_command(mut args: Vec<String>) -> Vec<String> {
    let Some(given) = args.get(1).filter(|a| !a.starts_with('-')).cloned() else {
        return args;
    };
    let names: Vec<String> = Cli::command()
        .get_subcommands()
        .map(|c| c.get_name().to_string())
        .collect();
    if names.contains(&given) {
        return args;
    }
    let parts: Vec<String> = given.to_lowercase().split(':').map(String::from).collect();
    let matches: Vec<&String> = names
        .iter()
        .filter(|name| {
            let segments: Vec<&str> = name.split(':').collect();
            segments.len() == parts.len()
                && segments
                    .iter()
                    .zip(&parts)
                    .all(|(s, p)| s.starts_with(p.as_str()))
        })
        .collect();
    if let [only] = matches[..] {
        args[1] = only.clone();
    }
    args
}

fn auth_login(
    out: &Out,
    prompt: &Prompt,
    options: [Option<String>; 3],
    port: u16,
    scopes: &str,
    no_browser: bool,
) -> Outcome {
    let [client_id, client_secret, server] = options.map(|o| o.filter(|v| truthy(v)));
    let (app, site) = jira::load_session().map(|s| (s.app, s.site)).unzip();
    let client_id = or_prompt(
        client_id.or_else(|| app.as_ref().map(|a| a.client_id.clone())),
        || prompt.text("Client ID", true),
    )?;
    // A saved secret only belongs to its own app.
    let saved_secret = app
        .filter(|a| a.client_id == client_id)
        .map(|a| a.client_secret);
    let client_secret = or_prompt(client_secret.or(saved_secret), || prompt.password("Secret"))?;
    let app = oauth::App {
        client_id,
        client_secret,
    };
    let (tokens, id) = app.login(scopes, port, |url| {
        println!("\n  Callback URL: {}", oauth::callback_url(port));
        println!("\n  Authorize jira in your browser:\n\n  {url}\n");
        if !no_browser {
            open_browser(url);
        }
    })?;

    let mut sites = oauth::sites(&tokens)?;
    let names: Vec<String> = sites.iter().map(|s| s.server.clone()).collect();
    let wanted = match server {
        Some(server) => server.trim_end_matches('/').to_string(),
        None => match &names[..] {
            [] => return Err("This login has no access to any Jira site.".into()),
            [only] => only.clone(),
            _ if !prompt.interactive => {
                return Err(format!("Pick a site with --server: {}", names.join(", ")));
            }
            _ => {
                let options: Vec<_> = names.iter().map(|n| (n.clone(), n.clone())).collect();
                let saved = site.map(|s| s.server).filter(|s| names.contains(s));
                prompt.select("Jira site", &options, saved.as_deref())?
            }
        },
    };
    let Some(index) = sites.iter().position(|s| s.server == wanted) else {
        return Err(format!(
            "This login has no access to {wanted}. Available: {}",
            names.join(", ")
        ));
    };
    let site = sites.swap_remove(index);
    let session = oauth::Session {
        app,
        tokens,
        site,
        id,
    };
    jira::save_session(&session)?;
    out.info(&format!(
        "Logged in to {wanted}. Session saved to {}",
        jira::config_path().display()
    ));
    after_login(out)?;
    Ok(true)
}

/// A first login becomes the active profile; a later one says how to switch.
fn after_login(out: &Out) -> Result<(), String> {
    let (name, active) = (jira::profile(), jira::active_profile());
    if name == active {
        return Ok(());
    }
    if jira::profiles().iter().any(|(n, _)| *n == active) {
        out.info(&format!(
            "Profile {active} stays active. Switch with \"jira auth:use {name}\", or pass --profile={name}"
        ));
        return Ok(());
    }
    jira::activate_profile(name)
}

fn auth_save(out: &Out, prompt: &Prompt, options: [Option<String>; 6]) -> Outcome {
    let [server, auth_type, username, token, project, board] =
        options.map(|o| o.filter(|v| truthy(v)));
    let server = or_prompt(server, || {
        prompt.text_validated(
            "Jira server URL (e.g. https://your-domain.atlassian.net)",
            |v| (!is_url(v)).then_some("Please enter a valid URL."),
        )
    })?;
    let auth_type = or_prompt(auth_type, || {
        let options = [
            ("basic", "Basic (Email + API Token)"),
            ("bearer", "Bearer (Personal Access Token)"),
        ]
        .map(|(v, l)| (v.into(), l.into()));
        prompt.select("Authentication type", &options, Some("basic"))
    })?;
    if auth_type != "basic" && auth_type != "bearer" {
        out.error("Invalid --auth-type. Use \"basic\" or \"bearer\".");
        return Ok(false);
    }
    let basic = auth_type == "basic";
    let username = or_prompt(username, || {
        prompt.text(if basic { "Email address" } else { "Username" }, true)
    })?;
    let api_token = or_prompt(token, || {
        prompt.password(if basic {
            "API Token"
        } else {
            "Personal Access Token"
        })
    })?;
    let project = or_prompt(project, || {
        prompt.text("Default project key (optional)", false)
    })?;
    let board = or_prompt(board, || prompt.text("Default board ID (optional)", false))?;
    let credentials = Credentials {
        server: server.trim_end_matches('/').to_string(),
        username,
        api_token,
        bearer: !basic,
        project: Some(project).filter(|p| truthy(p)),
        board_id: Some(board).filter(|b| truthy(b)).map(|b| php_int(&b)),
        oauth: None,
    };
    let path = jira::config_path().display().to_string();
    credentials.save()?;
    out.info(&format!("Credentials saved to {path}"));
    after_login(out)?;
    Ok(true)
}

/// `filter_var($value, FILTER_VALIDATE_URL)`, roughly: scheme://host...
fn is_url(value: &str) -> bool {
    value.split_once("://").is_some_and(|(scheme, rest)| {
        !scheme.is_empty()
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
            && rest
                .split(['/', '?', '#'])
                .next()
                .is_some_and(|host| !host.is_empty() && !host.contains(char::is_whitespace))
    })
}

fn open(out: &Out, key: Option<String>) -> Outcome {
    let Some(credentials) = Credentials::load() else {
        out.error(&jira::not_authenticated());
        return Ok(false);
    };
    let base = credentials.server.trim_end_matches('/');
    let url = match key {
        Some(key) if key.contains('-') => format!("{base}/browse/{key}"),
        Some(key) => format!("{base}/jira/software/projects/{key}/board"),
        None => base.to_string(),
    };
    open_browser(&url);
    out.info(&format!("Opening {url}"));
    Ok(true)
}

/// Launch the default browser (`$BROWSER` when set); failures are ignored
/// like in the PHP version.
fn open_browser(url: &str) {
    use std::process::Command as Process;
    let mut command = match std::env::var("BROWSER").ok().filter(|b| !b.is_empty()) {
        Some(browser) => {
            let mut c = Process::new(browser);
            c.arg(url);
            c
        }
        None if cfg!(windows) => {
            #[cfg_attr(not(windows), allow(unused_mut))]
            let mut c = Process::new("cmd");
            #[cfg(windows)]
            std::os::windows::process::CommandExt::raw_arg(
                &mut c,
                format!("/C start \"\" \"{url}\""),
            );
            c
        }
        None if cfg!(target_os = "macos") => {
            let mut c = Process::new("open");
            c.arg(url);
            c
        }
        None => {
            let mut c = Process::new("xdg-open");
            c.arg(url);
            c
        }
    };
    // Not waited for: xdg-open can stay in the foreground with the browser.
    let _ = command
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

fn issue_comment(
    out: &Out,
    prompt: &Prompt,
    key: &str,
    body: Option<String>,
    file: Option<String>,
    marker: Option<String>,
) -> Outcome {
    let client = Client::new()?;
    let file = file.filter(|f| truthy(f));
    let marker = marker.filter(|m| truthy(m));
    let Some(file) = file else {
        if marker.is_some() {
            out.error("--marker requires --file.");
            return Ok(false);
        }
        let body = stdin_dash(body);
        let body = or_prompt(body, || prompt.textarea("Comment", true))?;
        client.post(
            &rest(&format!("issue/{key}/comment")),
            &json!({"body": jira::doc(vec![jira::paragraph(&body)])}),
        )?;
        out.info(&format!("Comment added to {key}."));
        return Ok(true);
    };
    let Some(markdown) = read_text_source(&file) else {
        out.error(&format!("File not found: {file}"));
        return Ok(false);
    };
    let mut content = jira::from_markdown(&markdown);
    let comments_path = rest(&format!("issue/{key}/comment"));
    let Some(marker) = marker else {
        client.post(&comments_path, &json!({"body": jira::doc(content)}))?;
        out.info(&format!("Comment added to {key}."));
        return Ok(true);
    };
    // Re-running with the same marker edits that comment instead of piling up duplicates.
    let comments = client.get(&comments_path, &[])?;
    let existing = items(&comments, "comments")
        .into_iter()
        .find(|c| jira::body_text(get(c, "body")).contains(&marker))
        .map(|c| or(c, "id", ""));
    content.insert(0, jira::paragraph(&marker));
    let body = json!({"body": jira::doc(content)});
    match existing {
        Some(id) => {
            client.put(&format!("{comments_path}/{id}"), &body)?;
            out.info(&format!("Comment updated on {key}."));
        }
        None => {
            client.post(&comments_path, &body)?;
            out.info(&format!("Comment added to {key}."));
        }
    }
    Ok(true)
}

fn issue_view(out: &Out, key: &str, with_comments: bool) -> Outcome {
    let client = Client::new()?;
    let issue = client.get(&rest(&format!("issue/{key}")), &[])?;
    let fields = get(&issue, "fields").unwrap_or(&Value::Null);
    let status = nested(fields, &["status", "name"]).unwrap_or("Unknown".into());
    let names = |field: &str, name: Option<&str>| {
        let joined = items(fields, field)
            .into_iter()
            .map(|v| name.map_or_else(|| text(v), |n| or(v, n, "")))
            .collect::<Vec<_>>()
            .join(", ");
        if joined.is_empty() {
            "-".into()
        } else {
            joined
        }
    };
    println!();
    out.line(&format!(
        "  <fg=white;options=bold>{}</> {}",
        or(&issue, "key", ""),
        or(fields, "summary", "")
    ));
    println!();
    out.table(
        &["Field", "Value"],
        &[
            row(&[
                "Type",
                &nested(fields, &["issuetype", "name"]).unwrap_or("Unknown".into()),
            ]),
            row(&["Status", &colorize(&status, state_color(&status))]),
            row(&[
                "Priority",
                &nested(fields, &["priority", "name"]).unwrap_or("-".into()),
            ]),
            row(&[
                "Assignee",
                &nested(fields, &["assignee", "displayName"]).unwrap_or("Unassigned".into()),
            ]),
            row(&[
                "Reporter",
                &nested(fields, &["reporter", "displayName"]).unwrap_or("-".into()),
            ]),
            row(&["Labels", &names("labels", None)]),
            row(&["Components", &names("components", Some("name"))]),
            row(&[
                "Created",
                &format_date(get(fields, "created").map(text).as_deref()),
            ]),
            row(&[
                "Updated",
                &format_date(get(fields, "updated").map(text).as_deref()),
            ]),
        ],
    );
    let description = match get(fields, "description") {
        Some(Value::String(s)) => s.clone(),
        Some(d @ Value::Object(o)) if o.contains_key("content") => jira::adf_text(d, true),
        _ => String::new(),
    };
    if truthy(&description) {
        println!();
        out.info("Description");
        out.line(&description);
    }
    if with_comments {
        let response = client.get(&rest(&format!("issue/{key}/comment")), &[])?;
        let comments = items(&response, "comments");
        if !comments.is_empty() {
            println!();
            out.info("Comments");
            for comment in comments {
                out.line(&format!(
                    "  <fg=cyan>{}</> - {}",
                    nested(comment, &["author", "displayName"]).unwrap_or("Unknown".into()),
                    format_date(get(comment, "created").map(text).as_deref())
                ));
                out.line(&format!("  {}", jira::body_text(get(comment, "body"))));
                println!();
            }
        }
    }
    Ok(true)
}

fn build_jql(
    project: Option<String>,
    kind: Option<String>,
    status: Option<String>,
    priority: Option<String>,
    assignee: Option<String>,
    reporter: Option<String>,
    label: Option<String>,
) -> String {
    let given = |v: Option<String>| v.filter(|v| truthy(v));
    let me_or = |field: &str, v: String| {
        if v == "me" {
            format!("{field} = currentUser()")
        } else {
            format!("{field} = \"{v}\"")
        }
    };
    let conditions: Vec<String> = [
        given(project).map(|v| format!("project = \"{v}\"")),
        given(kind).map(|v| format!("issuetype = \"{v}\"")),
        given(status).map(|v| format!("status = \"{v}\"")),
        given(priority).map(|v| format!("priority = \"{v}\"")),
        given(assignee).map(|v| me_or("assignee", v)),
        given(reporter).map(|v| me_or("reporter", v)),
        given(label).map(|v| format!("labels = \"{v}\"")),
    ]
    .into_iter()
    .flatten()
    .collect();
    if conditions.is_empty() {
        // Jira refuses a query without a restriction; this one matches every issue.
        "project is not EMPTY ORDER BY created DESC".into()
    } else {
        format!("{} ORDER BY created DESC", conditions.join(" AND "))
    }
}

/// Priority, assignee, labels and components shared by issue:create/edit.
fn common_fields(
    fields: &mut Map<String, Value>,
    priority: Option<String>,
    assignee: Option<String>,
    labels: Vec<String>,
    components: Vec<String>,
) {
    if let Some(priority) = priority.filter(|p| truthy(p)) {
        fields.insert("priority".into(), json!({"name": priority}));
    }
    if let Some(assignee) = assignee.filter(|a| truthy(a)) {
        fields.insert("assignee".into(), json!({"accountId": assignee}));
    }
    if !labels.is_empty() {
        fields.insert("labels".into(), json!(labels));
    }
    if !components.is_empty() {
        let components: Vec<Value> = components.iter().map(|c| json!({"name": c})).collect();
        fields.insert("components".into(), components.into());
    }
}

fn account_id(client: &Client) -> Result<Value, String> {
    let me = client.get(&rest("myself"), &[])?;
    Ok(get(&me, "accountId").cloned().unwrap_or(Value::Null))
}

/// `$this->option('x') ?: prompt(...)`.
fn or_prompt(
    value: Option<String>,
    ask: impl FnOnce() -> Result<String, String>,
) -> Result<String, String> {
    match value.filter(|v| truthy(v)) {
        Some(v) => Ok(v),
        None => ask(),
    }
}

/// `--x=-` reads the value from stdin.
fn stdin_dash(value: Option<String>) -> Option<String> {
    match value.as_deref() {
        Some("-") => read_text_source("-"),
        _ => value,
    }
}

/// Text from a file, or stdin for "-"; None when the file does not exist.
fn read_text_source(path: &str) -> Option<String> {
    if path == "-" {
        let mut bytes = Vec::new();
        std::io::stdin().read_to_end(&mut bytes).ok()?;
        return Some(String::from_utf8_lossy(&bytes).into_owned());
    }
    if !std::path::Path::new(path).is_file() {
        return None;
    }
    std::fs::read(path)
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// `renderTable`: the table, or "No results found." without rows.
fn render_table(out: &Out, headers: &[&str], rows: &[Vec<String>]) {
    if rows.is_empty() {
        out.info("No results found.");
    } else {
        out.table(headers, rows);
    }
}

fn row(cells: &[&str]) -> Vec<String> {
    cells.iter().map(|c| c.to_string()).collect()
}

fn yes_no(value: Option<&Value>) -> &'static str {
    if value.is_some_and(|v| !php_empty(v)) {
        "Yes"
    } else {
        "No"
    }
}

/// Rows built from each item of `$response[key] ?? []`.
fn list(response: &Value, key: &str, f: impl Fn(&Value) -> Vec<String>) -> Vec<Vec<String>> {
    items(response, key).into_iter().map(f).collect()
}

/// `$value[key] ?? []` as a list of items.
fn items<'a>(value: &'a Value, key: &str) -> Vec<&'a Value> {
    get(value, key).map(entries).unwrap_or_default()
}

/// `foreach ((array) $value as $item)`.
fn entries(value: &Value) -> Vec<&Value> {
    match value {
        Value::Object(m) => m.values().collect(),
        Value::Array(a) => a.iter().collect(),
        Value::Null => vec![],
        other => vec![other],
    }
}

/// `$value[key] ?? $default` as text.
fn or(value: &Value, key: &str, default: &str) -> String {
    get(value, key).map_or_else(|| default.to_string(), text)
}

/// `$value['a']['b'] ?? null` as text.
fn nested(value: &Value, path: &[&str]) -> Option<String> {
    path.iter().try_fold(value, |v, key| get(v, key)).map(text)
}

fn colorize(value: &str, color: &str) -> String {
    format!("<fg={color}>{value}</>")
}

/// Jira state -> console colour, gray when unknown.
fn state_color(state: &str) -> &'static str {
    match state.to_ascii_uppercase().as_str() {
        "TO DO" | "OPEN" | "NEW" | "FUTURE" => "blue",
        "IN PROGRESS" | "ACTIVE" | "BUILDING" => "yellow",
        "DONE" | "CLOSED" | "RESOLVED" | "RELEASED" => "green",
        "DECLINED" | "REJECTED" | "BLOCKED" => "red",
        _ => "gray",
    }
}

/// `mb_substr($s, 0, $n)`.
fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// `(new DateTime($date))->format('Y-m-d H:i')` for Jira's ISO 8601 dates;
/// '-' for missing or unparseable ones.
// ponytail: keeps the date's own offset like PHP; only ISO dates are parsed.
fn format_date(date: Option<&str>) -> String {
    let Some(date) = date.filter(|d| !d.is_empty()) else {
        return "-".into();
    };
    let digits = |s: &str, at: &[usize]| {
        at.iter()
            .all(|i| s.as_bytes().get(*i).is_some_and(u8::is_ascii_digit))
    };
    let b = date.as_bytes();
    let is_date =
        date.len() >= 10 && digits(date, &[0, 1, 2, 3, 5, 6, 8, 9]) && b[4] == b'-' && b[7] == b'-';
    if !is_date {
        return "-".into();
    }
    if date.len() == 10 {
        return format!("{} 00:00", &date[..10]);
    }
    let has_time = matches!(b[10], b'T' | b't' | b' ')
        && date.len() >= 16
        && digits(date, &[11, 12, 14, 15])
        && b[13] == b':';
    if has_time {
        format!("{} {}", &date[..10], &date[11..16])
    } else {
        "-".into()
    }
}

fn self_update(out: &Out, check: bool) -> bool {
    let current = env!("CARGO_PKG_VERSION");
    out.info(&format!("Current version: <comment>{current}</comment>"));

    let releases = match self_update::backends::github::Update::configure()
        .repo_owner(REPO_OWNER)
        .repo_name(REPO_NAME)
        .bin_name("jira")
        .current_version(current)
        .build()
        .and_then(|u| u.get_latest_release())
    {
        Ok(r) => r,
        Err(e) => {
            out.error(&format!("Failed to fetch latest release from GitHub: {e}"));
            return false;
        }
    };
    let Some(release) = releases.latest() else {
        out.error("Invalid release data from GitHub.");
        return false;
    };
    let latest = release.version().trim_start_matches('v').to_string();

    if !self_update::version::bump_is_greater(current, &latest).unwrap_or(false) {
        out.info("You are already using the latest version.");
        return true;
    }
    out.info(&format!(
        "A new version is available: <comment>{latest}</comment>"
    ));
    if check {
        return true;
    }

    let target = self_update::get_target();
    let ext = if cfg!(windows) { "zip" } else { "tar.gz" };
    let asset_name = format!("{REPO_NAME}-{latest}-{target}.{ext}");
    let Some(asset) = release.assets().iter().find(|a| a.name() == asset_name) else {
        out.error(&format!(
            "Release asset {asset_name} not found in the latest release."
        ));
        return false;
    };

    let result = (|| -> Result<(), String> {
        let tmp = std::env::temp_dir().join(format!("jira_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        let archive = tmp.join(&asset_name);
        out.task("Downloading update", || {
            let mut file = std::fs::File::create(&archive).map_err(|e| e.to_string())?;
            self_update::Download::from_url(asset.download_url())
                .request_header("Accept", "application/octet-stream")
                .download_to(&mut file)
                .map_err(|e| format!("Failed to download the update: {e}"))
        })?;
        let bin = format!("jira{}", std::env::consts::EXE_SUFFIX);
        let replaced = out.task("Replacing binary", || {
            self_update::Extract::from_source(&archive)
                .extract_file(&tmp, &bin)
                .map_err(|e| format!("Failed to extract the update: {e}"))?;
            self_replace::self_replace(tmp.join(&bin))
                .map_err(|e| format!("Failed to replace the binary: {e}"))
        });
        let _ = std::fs::remove_dir_all(&tmp);
        replaced
    })();

    if let Err(e) = result {
        out.error(&e);
        return false;
    }
    println!();
    out.info(&format!(
        "Successfully updated to <comment>{latest}</comment>."
    ));
    true
}

/// PHP's `(int)` cast: leading integer, or 0.
fn php_int(s: &str) -> i64 {
    let s = s.trim_start();
    let end = s
        .char_indices()
        .find(|&(i, c)| !(c.is_ascii_digit() || (i == 0 && (c == '-' || c == '+'))))
        .map_or(s.len(), |(i, _)| i);
    s[..end].parse().unwrap_or(0)
}

/// PHP truthiness of a string: "" and "0" are falsy.
fn truthy(s: &str) -> bool {
    !matches!(s, "" | "0")
}

/// PHP's `empty()` on a decoded JSON value.
fn php_empty(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Bool(b) => !b,
        Value::Number(n) => n.as_f64() == Some(0.0),
        Value::String(s) => !truthy(s),
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
    }
}

/// `$value['key'] ?? null`: missing and null are the same thing.
pub fn get<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key).filter(|v| !v.is_null())
}

/// A scalar the way PHP's `(string)` cast prints it.
pub fn text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Bool(true) => "1".into(),
        Value::Bool(false) | Value::Null => String::new(),
        Value::Number(n) => match n.as_f64() {
            Some(f) if n.is_f64() && f.fract() == 0.0 && f.abs() < 1e15 => (f as i64).to_string(),
            _ => n.to_string(),
        },
        Value::Array(_) | Value::Object(_) => "Array".into(),
    }
}

/// What PHP's json_decode/json_encode round trip does to a map: an empty one
/// or one keyed 0..n becomes a list.
fn php_normalize(value: &Value) -> Value {
    match value {
        Value::Object(m) => {
            let is_list = m.keys().enumerate().all(|(i, k)| *k == i.to_string());
            if is_list {
                Value::Array(m.values().map(php_normalize).collect())
            } else {
                Value::Object(
                    m.iter()
                        .map(|(k, v)| (k.clone(), php_normalize(v)))
                        .collect(),
                )
            }
        }
        Value::Array(a) => Value::Array(a.iter().map(php_normalize).collect()),
        other => other.clone(),
    }
}

/// `json_encode($v, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES)`: 4-space
/// indent, non-ASCII as `\uXXXX`.
pub fn php_json_pretty(value: &Value) -> String {
    use serde::Serialize;
    let mut buf = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, formatter);
    php_normalize(value)
        .serialize(&mut ser)
        .expect("JSON values always serialize");
    // Non-ASCII only ever appears inside strings, so escaping it here is safe.
    let mut s = String::with_capacity(buf.len());
    for c in String::from_utf8(buf)
        .expect("serde_json writes UTF-8")
        .chars()
    {
        if c.is_ascii() {
            s.push(c);
        } else {
            let mut units = [0u16; 2];
            for u in c.encode_utf16(&mut units) {
                s.push_str(&format!("\\u{u:04x}"));
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_jql_from_filters() {
        assert_eq!(
            build_jql(None, None, None, None, None, None, None),
            "project is not EMPTY ORDER BY created DESC"
        );
        assert_eq!(
            build_jql(
                Some("PROJ".into()),
                Some("Bug".into()),
                None,
                None,
                Some("me".into()),
                Some("Ann".into()),
                Some("x".into())
            ),
            "project = \"PROJ\" AND issuetype = \"Bug\" AND assignee = currentUser() AND reporter = \"Ann\" AND labels = \"x\" ORDER BY created DESC"
        );
    }

    #[test]
    fn formats_dates_like_php() {
        assert_eq!(
            format_date(Some("2024-01-15T10:30:00.000+0000")),
            "2024-01-15 10:30"
        );
        assert_eq!(format_date(Some("2024-01-15")), "2024-01-15 00:00");
        assert_eq!(format_date(Some("soon")), "-");
        assert_eq!(format_date(None), "-");
    }

    #[test]
    fn php_casts_and_colors() {
        assert_eq!(php_int("42abc"), 42);
        assert_eq!(php_int("x"), 0);
        assert!(!truthy("0"));
        assert_eq!(state_color("in progress"), "yellow");
        assert_eq!(state_color("Bug"), "gray");
        assert_eq!(cut("héllo", 2), "hé");
        assert!(is_url("https://x.atlassian.net"));
        assert!(!is_url("x.atlassian.net"));
    }
}
