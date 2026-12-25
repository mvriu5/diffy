![Diffy — A native GitHub dashboard for Windows and macOS](docs/images/banner.png)

# Diffy

A native GitHub dashboard for **Windows and macOS**. See which pull requests need your review, which checks failed, and which issues already have a fix in progress.

[Releases](https://github.com/mvriu5/diffy/releases) · [Development builds](https://github.com/mvriu5/diffy/actions/workflows/desktop.yml) · [Build from source](docs/guide.md#build-from-source) · [User guide](docs/guide.md)

![Diffy dashboard with two review requests, PR #252 nested under issue #241, and a failed check on PR #187](docs/images/dashboard.png)

The [experimental iPhone companion](mobile/README.md) includes a standalone web demo. Pairing requires the matching desktop from the mobile branch.

## Get started

When a release is available, choose the Windows x64 setup or the Apple silicon macOS package. Release builds require verified signatures. CI previews use temporary signing identities. On macOS, install [GitHub CLI](https://cli.github.com/) separately. See [updates and tray settings](docs/guide.md#updates-and-system-tray).

For a portable development build, download the ZIP for your platform from a successful **Desktop** workflow run.

- **Windows** — Extract the portable ZIP with its tools folder and licenses, then run `diffy.exe`. GitHub CLI is included.
- **macOS** — Install [GitHub CLI](https://cli.github.com/), unzip the app, and open Diffy.

Diffy uses your active GitHub CLI account. If prompted, sign in with the code shown in the app. [How sign-in and local caching work](docs/guide.md#desktop-for-macos-and-windows)

## Find your next review

Press **Ctrl+K** on Windows or **⌘K** on macOS and choose **Review next PR**. You can also search by issue number or repository. Open a pull request to inspect the diff, read CI logs, and leave feedback.

![Review of PR #248 in Diffy with the changed file, its diff and a form to comment, approve or request changes](docs/images/review.png)

*The screenshots come from the interactive preview on the Diffy website and show sample data.*

## From issue to pull request

![Diffy chat where three agents build issue #241 in separate Git worktrees](docs/images/agents.png)

With a [coding agent](docs/guide.md#chat-and-local-agents) configured, choose **Build** on an open issue without a linked PR. The agent works in a separate Git worktree. Review the diff before you **Commit and Push**, then open a draft or ready-to-review PR.

[Notes](docs/guide.md#notes) · [Hatch](docs/guide.md#hatch) · [GitHub Actions](docs/guide.md#actions) · [Notifications](docs/guide.md#dashboard-and-notification-preferences) · [AI and data sharing](docs/guide.md#optional-ai-features)
