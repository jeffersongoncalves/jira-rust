# Privacy Policy

Last updated: January 1, 2027

This policy covers jira-rust (the `jira` command), a command-line tool for Jira Cloud published by Jefferson Gonçalves at <https://github.com/jeffersongoncalves/jira-rust>.

**In short:** `jira` runs on your computer and talks to Jira. It has no server of its own, no telemetry, no analytics and no ads. The developer does not receive your data.

## What is stored on your computer

| Data | Where |
|------|-------|
| Browser login: OAuth client ID and secret, access token, refresh token and expiry time, plus the address and ID of your Jira site | The config file |
| API token login: your Jira server address, email or username, and API token | The config file |
| Optional default project and board, the names of your saved profiles, and which one is active | The config file |

The config file is `%USERPROFILE%\.jira-cli\config.json` on Windows, `~/.jira-cli/config.json` on macOS and Linux.

**It is plain text, not encrypted.** On macOS and Linux its permissions let only your user read it. On Windows it has the permissions of your user folder. Anyone who can read it can use the saved login.

## What is sent, and to whom

All connections use HTTPS, unless you configure a different address yourself.

- **Your Jira site** and, with the browser login, **Atlassian** (`auth.atlassian.com` and `api.atlassian.com`): your sign-in, and the data each command reads or changes, such as issues, comments, work logs, sprints, boards and projects. These requests carry your access token, or your username and API token.
- **GitHub**, only when you run `jira self-update`: a request for the latest release, and its download.

As with any connection, each service also sees your IP address. Atlassian handles this data under the [Atlassian Privacy Policy](https://www.atlassian.com/legal/privacy-policy). Your organization may run your Jira site and have its own rules.

`jira` opens your browser when you sign in or open an issue.

`jira` does not send your data to the developer, and the developer does not sell or share it.

## How to delete your data

- **One login:** run `jira auth:remove <profile>`. `jira auth:list` shows the names.
- **Everything:** delete the `.jira-cli` folder in your home folder.

Uninstalling `jira` does not delete the config file. Deleting a saved login does not cancel it at Atlassian. To do that, revoke the API token in your [Atlassian account](https://id.atlassian.com/manage-profile/security/api-tokens), or remove the app under connected apps in your Atlassian account.

Data stays on your computer until you delete it.

## Changes and contact

Changes to this policy are published in this file, and its history is public in the repository. For privacy questions, write to the contact address in the [security policy](.github/SECURITY.md).
