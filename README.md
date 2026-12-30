![jira-rust](banners/jira-rust.png)

# jira-rust

[Jira Cloud](https://www.atlassian.com/software/jira) from the terminal: list, view, create, edit, move, assign, comment on and log time against issues, manage epics and sprints, and list boards, projects and releases. One native `jira` binary.

```console
> jira issue:list --project=PROJ --limit=3
+--------+------+-------------+----------+-------------------+------------+------------------+
| Key    | Type | Status      | Priority | Summary           | Assignee   | Updated          |
+--------+------+-------------+----------+-------------------+------------+------------------+
| PROJ-3 | Task | To Do       | Medium   | Add dark mode     | Unassigned | 2024-01-17 09:12 |
| PROJ-2 | Bug  | In Progress | High     | Fix login bug     | John Doe   | 2024-01-16 14:00 |
| PROJ-1 | Task | Done        | Low      | Set up CI         | Jane Smith | 2024-01-15 10:30 |
+--------+------+-------------+----------+-------------------+------------+------------------+
```

It replaces [jira-cli](https://github.com/jeffersongoncalves/jira-cli), the PHP version: same command, same options, same saved credentials, no runtime to install.

## Install

**Scoop**

```console
scoop bucket add jira-rust https://github.com/jeffersongoncalves/jira-rust
scoop install jira-rust
```

**winget**

```console
winget install JeffersonGoncalves.JiraRust
```

**Cargo**

```console
cargo install jeffersongoncalves-jira-rust
```

**Download**: grab the archive for your machine from [Releases](https://github.com/jeffersongoncalves/jira-rust/releases) (`x86_64-pc-windows-msvc` for most PCs, `aarch64-pc-windows-msvc` for ARM) and put `jira.exe` in a folder on your `PATH`. Linux (static musl) and macOS builds are there too.

Coming from jira-cli? Run `composer global remove jeffersongoncalves/jira-cli` first so the two `jira` commands don't clash. Your saved credentials keep working.

## Getting started

Two ways in: a browser login that renews itself, or an API token that you replace when it expires (better for CI).

### Browser login (OAuth)

Create an app once in the [Atlassian developer console](https://developer.atlassian.com/console/myapps/) (**Create > OAuth 2.0 integration**):

- **Authorization > OAuth 2.0 (3LO)**: callback URL `http://localhost:8977/callback`
- **Permissions > Jira API**: add every scope below

| Scope | Used by |
|-------|---------|
| `read:jira-work`, `write:jira-work` | issues, comments, worklogs, projects and releases |
| `read:jira-user` | `me`, and `me` as an assignee |
| `read:board-scope:jira-software`, `read:project:jira` | `board:list` |
| `read:sprint:jira-software`, `write:sprint:jira-software` | `sprint:*` |
| `write:epic:jira-software` | `epic:add`, `epic:remove` |

Then log in with the client ID and secret from the app's **Settings**:

```console
jira auth:login                      # prompts for the client ID and secret, then opens the browser
jira auth:login --server=https://your-domain.atlassian.net   # when you granted access to several sites
```

`jira` renews the access token on its own; the login only lapses after 90 days without use. Running `auth:login` again reuses the saved app. Port taken? Pass `--port=<port>` and use the same one in the callback URL. `--scopes` requests other scopes than the ones above, and `--no-browser` only prints the authorization URL.

The browser login wins over a saved API token; `jira auth:save` switches back to the token and removes the login and its client ID and secret from the config file.

### API token

1. Create an API token at [id.atlassian.com/manage-profile/security/api-tokens](https://id.atlassian.com/manage-profile/security/api-tokens). It inherits your account's permissions.
2. Save your credentials:

```console
jira auth:save                       # prompts for server, auth type, email and token
jira auth:save -n --server=https://your-domain.atlassian.net --username=you@example.com --token=YOUR_TOKEN
jira auth:show                       # masked token
```

`--auth-type=bearer` sends the token as `Authorization: Bearer` (personal access tokens); the default `basic` sends email + API token. `--project` and `--board` store a default project key and board ID.

### Several accounts or sites

Save each login under a profile name. Both `auth:login` and `auth:save` take `--profile`:

```console
jira auth:login --profile=work
jira auth:login --profile=client     # another account or site
jira auth:list                       # * marks the one in use
jira auth:use client                 # switch
jira issue:list --profile=work --project=PROJ   # only for this command
jira auth:remove client              # delete the saved login
```

`--profile` wins over the `JIRA_PROFILE` environment variable, which wins over `auth:use`. A login saved without `--profile` goes to the profile in use, `default` at first. With several profiles, commands that change something in Jira print the profile and site they write to on stderr.

An OAuth app is private to the account that created it. To log in with another account, turn on **Distribution > Enable sharing** in the app, or create one in that account.

### Where it is saved

Credentials (API token or OAuth session) are stored unencrypted in `~/.jira-cli/config.json` (`HOME`, then `USERPROFILE`), the same file the PHP version used, with `0600` permissions on Linux and macOS.

## Commands

Options are given as `--name=value` or `--name value`. Commands that ask a question (missing `--summary`, a confirmation, a pick list) read the answer from stdin; `-n` skips every question (confirmations answer "no", required values fail with "Required.").

### Issues

| Command | Description |
|---------|-------------|
| `issue:list` | List/search issues: `--project`, `--type`, `--status`, `--priority`, `--assignee` (`me` for yourself), `--reporter`, `--label`, `--jql` (overrides the filters), `--limit=20` |
| `issue:view <key>` | View issue details, `--comments` to include comments |
| `issue:create` | Create an issue: `--project`, `--type`, `--summary`, `--description` (`-` for stdin), `--description-file` (markdown, `-` for stdin), `--priority`, `--assignee`, `--label=*`, `--component=*` |
| `issue:edit <key>` | Edit an issue: same options as `issue:create` except project/type |
| `issue:move <key>` | Transition an issue, `--status=Done` or pick from a list |
| `issue:assign <key> [user]` | Assign (`me`, an account ID, or nothing to unassign) |
| `issue:delete <key>` | Delete an issue, `--force` to skip the confirmation |
| `issue:comment <key>` | Comment: `--body` (`-` for stdin), `--file` (markdown, `-` for stdin), `--marker` (with `--file`: update the comment holding that marker instead of adding a new one) |
| `issue:worklog <key>` | Log time (`--time=2h`, `--comment`) or list worklogs (`--list`) |
| `issue:link <inward> <outward>` | Link two issues, `--type=Blocks` or pick from a list |
| `issue:unlink <linkId>` | Remove an issue link |
| `issue:clone <key>` | Duplicate an issue |
| `issue:watch <key>` | Watch an issue |

Markdown files support `#`/`##`/`###` headings, `-`/`*` bullet lists and paragraphs, converted to Atlassian Document Format.

### Epics, sprints, boards, projects and releases

| Command | Description |
|---------|-------------|
| `epic:list --project=KEY` | List epics |
| `epic:create` | Create an epic: `--project`, `--summary`, `--description` |
| `epic:add <epic> <issues...>` | Add issues to an epic |
| `epic:remove <issues...>` | Remove issues from their epic |
| `sprint:list --board=ID` | List sprints, `--state=active\|closed\|future` |
| `sprint:add <sprint> <issues...>` | Add issues to a sprint |
| `sprint:close <sprint>` | Close a sprint, `--force` to skip the confirmation |
| `board:list` | List boards, `--project` to filter |
| `project:list` | List accessible projects |
| `release:list --project=KEY` | List project versions |

### Utilities

| Command | Description |
|---------|-------------|
| `me` | Show the authenticated user |
| `open [key]` | Open an issue (`PROJ-123`), a project board (`PROJ`) or the site in the browser (`$BROWSER` when set) |
| `serverinfo` | Show Jira server information |
| `self-update` | Download the latest release and replace `jira` (`--check` only checks) |

If you installed with Scoop, winget or Cargo, update through them instead of `self-update` so they keep track of the version.

Commands can be abbreviated like in Symfony Console (`jira iss:vie PROJ-1`, `jira serv`).

## Configuration

| Variable | |
|----------|--|
| `JIRA_PROFILE` | saved login to use, see [Several accounts or sites](#several-accounts-or-sites) |
| `BROWSER` | program `open` launches instead of the default browser |
| `NO_COLOR` | turn colours off (`--ansi` / `--no-ansi` force them) |

## Exit codes

| Code | |
|------|--|
| 0 | success (including "No results found." and a cancelled confirmation) |
| 1 | not authenticated, API or network error, invalid input, or a usage error |

## Development

```console
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release      # target/release/jira(.exe)
```

Releases: bump `version` in `Cargo.toml`, commit, then push a tag with the same version (`git tag 0.2.0 && git push origin 0.2.0`). The workflow builds every target, publishes the release with all archives, and updates the Scoop manifest.

## License

MIT. See [LICENSE.md](LICENSE.md).
