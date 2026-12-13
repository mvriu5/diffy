# gitboard

A lean dashboard for your work on GitHub: assigned issues and pull requests, review requests and pipelines at a glance, with live status instead of constant reloading.

## Features

**Todos**
- Assigned issues and PRs, grouped by repository. Open PRs linked to your assigned issues appear beneath them even in the Issues filter, including PRs assigned to teammates.
- A separate "review requested" section and optional grouping for Dependabot and Renovate
- Live status via GitHub polling: CI, merge conflicts, reviews and comments
- Details right in the row: description, comments, changes (diff with syntax highlighting), pipeline with job logs
- Actions: merge, close and reopen (with undo), reviews, comments
- Edit project status and sprint (GitHub Projects) and "blocked by" inline
- Create issues, including several in a row
- After a push: a prompt with a dialog to open the pull request
- Notifications, rate-limit display, keyboard shortcuts

Hover over a red reviewer to read the review and inline feedback. Long
tooltips scroll. Hover over the conflict warning to load affected paths.
This optional lookup requires Git 2.40 or newer on PATH. It fetches the
base, head and common ancestor with a partial fetch into a temporary bare
repository and runs `git merge-tree`. Git may fetch additional file contents
as needed. No working tree is checked out. The temporary repository is
removed after the check. Results are cached in memory for one minute.

**Tabs**

Click an issue or pull request title or a repository name to open a full-page
tab. Click elsewhere on a dashboard row to expand it in place. Drag a tab
onto another to reorder them. Opening the same item again selects its tab
and keeps its scroll position and selected section. Use the sidebar to return
to the dashboard with tabs still open.

Gitboard restores open tabs in order and selects the last active view at
startup. The Gitboard configuration directory stores a local, unencrypted
`tabs-<login>.json` file per GitHub account. It contains URLs, titles, review
flags and navigation state. Signing out leaves this file in place. Page
contents load on demand. Unsent drafts are held in memory only.

Starting a review opens a separate tab for that pull request. Each review
keeps its selected file, comments and drafts while you switch tabs. Finish
or clear unsent drafts before closing a review tab.
Repository pages show the 30 most recently updated open items of each kind.

Use Ctrl+Tab and Ctrl+Shift+Tab to cycle through tabs, Ctrl+W to close the
active tab and Alt+Left or Alt+Right for history. Press R to refresh. The
external link in the page header opens the item on GitHub.

**Actions**
- Your latest workflow runs across all repositories

**Review**
- With an empty search, see up to five recent review requests, with ready PRs ahead of drafts. Use the arrow keys and Enter to start a review.
- Find pull requests assigned to you for review, inspect files and comment on selected lines
- Review progress is stored per account and pull request. Changed files become unchecked when reopened.

The interface is in English. Drafts are held in memory.

## Dashboard and notification preferences

In **Settings → Dashboard**, drag to reorder reviews, assigned work and other
issues. Recent pushes are always pinned above the list. Only the three sortable sections can be hidden. Exclude an owner or individual repository from the dashboard,
hide drafts, group or hide dependency updates and move blocked issues to the bottom.
Sorting applies within each group. Priority uses the first GitHub project's
single-select `Priority` field (P0–P4 or common English priority names).
Items without a recognized priority follow the ranked items.

In **Settings → Notifications**, choose **Show** and **Sound** independently.
Show controls the Notifications page and the unread badge in the sidebar. Sounds start disabled. Gitboard checks
the latest 50 unread GitHub threads and compares successive dashboard refreshes
for failed checks, approvals, change requests and merge readiness on your own
assigned PRs. These local events last for the current session. The first sync
establishes a baseline without playing a sound. Marking all as read affects only
visible entries. Preferences are stored locally in `Gitboard/preferences.json`
under the OS configuration directory and apply across accounts.

## Images

Gitboard previews Markdown images and HTML image tags in issue and PR descriptions,
history and review comments. Relative paths use the PR head commit or the issue
repository's default branch. The GitHub Contents API is used for repository
files. Some private attachments require a browser session and may not load.

Under **Settings → Appearance**, GitHub image loading defaults to on. External
images require a click unless enabled. Loading them exposes your IP address to
the host. Only HTTPS images on public hosts are supported. Gitboard checks
redirects and never forwards GitHub credentials to a redirected host.
Supported formats are PNG, JPEG, WebP and GIF, up to 10 MiB and 16 megapixels
with a maximum side of 8192 pixels. GIF animation is optional. Large animations
fall back to a still frame.

Click a preview to zoom with the wheel, pan by dragging, navigate within the
description or comment with the arrow keys, copy, save or open the image in a
browser. Escape closes the viewer. Up to three images load at once. The preview
cache has a 64 MiB budget in addition to the active viewer and decoding buffers.
Eligible unauthenticated responses are cached in a separate unencrypted
`images.sqlite3` database for up to 24 hours with a 150 MiB content budget.
Expired entries are removed on cache access. **Clear cache** removes previews
and cached image downloads. Authenticated downloads stay in memory.

## Optional AI features

Select ChatGPT (Codex CLI) or Claude (Claude Code) in the settings drawer.
Install the corresponding CLI and sign in with your subscription. If you are
already signed in, choose **Check and enable** under **Settings → AI**. Gitboard stores only
the provider choice and the selected model per provider in the OS credential store.
Choose the CLI default or a visible model from the local Codex catalog or a specific version reported by Claude Code. Legacy credentials under
Gitboard.AI / providers remain unused and can be removed manually.

- **Generate description** uses the title and current notes for an issue, or the
  title and filtered comparison patches for a PR. The result replaces the
  editable description. Creating the issue or PR remains a separate action.
- **Show summary** opens a right-hand drawer in PR details and Review.
  It uses the title, filtered
  description, linked issue numbers, change statistics, CI status and filtered
  diff excerpts. Select a suggested file to open its diff. Summaries can be
  reused for 24 hours from the local unencrypted GitHub cache per credential,
  repository, PR and head commit. Use the refresh icon to regenerate.
- **Analyze failure** opens a right-hand drawer. In Actions it uses an excerpt from the selected failed job.
  Gitboard looks among the workflow's 50 latest successes for an earlier run
  on the same branch and event, falling back to the last commit when possible.
  The PR pipeline view uses up to three failed job logs across up to five
  failing GitHub Actions runs and the PR comparison. Analyses are advisory
  and do not modify code or restart jobs.

The usage ring above Settings has two arcs that grow from the bottom. Its left arc shows
5-hour usage and its right arc shows weekly usage. Hover for percentages or
click to open **Settings → AI** with local reset times. Gitboard checks the
active provider on startup and every five minutes while connected. Refreshing
limits queries the signed-in CLI without sending a model prompt. Older CLIs
or unsupported plans may omit these values.

These actions send context via stdin to the selected CLI. Patch excerpts are
limited to 6,000 characters per file and 24,000 total. Log excerpts are limited
to 6,500 characters per job. Filters can miss secrets. Check your inputs first.
The CLI contacts its provider using your account. Plan limits and any
additional usage billing enabled on your account apply.

## Desktop for macOS and Windows

Gitboard uses Rust and [GPUI](https://github.com/zed-industries/gpui) for the entire desktop interface. The binary embeds Geist and Geist Mono. Include both font licenses from `desktop/src/native` when redistributing it.

Windows [MSIX packages](desktop/windows/README.md) include GitHub CLI and a
Start menu entry. The **Desktop** workflow produces unsigned development
artifacts. A Store submission requires Partner Center identity values and
Microsoft certification before users can install the Store-signed package.

For Windows, extract the portable Gitboard-Windows.zip with its tools folder and
licenses intact and run gitboard.exe. For macOS and local source builds,
install [GitHub CLI](https://cli.github.com/) separately. Launch Gitboard and select
**Mit GitHub anmelden** if prompted. Enter the displayed code at
[github.com/login/device](https://github.com/login/device). Gitboard uses
the CLI's active github.com account at startup. To switch accounts, use
`gh auth switch` and restart Gitboard. **Abmelden** in the profile disconnects Gitboard and removes its dashboard snapshot. Gitboard stays disconnected across restarts until you reconnect. The shared GitHub CLI login and the separate REST and avatar caches are retained. No web OAuth app, web sessions or
personal token in a project .env file are needed. Rust keeps the token outside the UI. The local Gitboard cache directory contains github.sqlite3 with unencrypted GitHub responses, potentially including private content. Entries are scoped by credential. REST responses are revalidated using ETags. Gitboard can reuse a dashboard snapshot for up to one hour. Before showing a preview, it checks the viewer and every cached item with GitHub while the current searches run. Avatar images are reused for up to 24 hours. These reuse limits do not erase stored data. Cache cleanup removes entries older than seven days on startup. The body budget is 64 MiB with a 2 MiB limit per entry.

## Build from source

Install stable Rust and the native build tools (Xcode on macOS or Visual Studio's Desktop development with C++ workload and Windows SDK on Windows). From the repository root run

```sh
cargo test --manifest-path desktop/Cargo.toml --release --locked
cargo run --manifest-path desktop/Cargo.toml --release --locked
```

The Windows executable is `desktop/target/release/gitboard.exe`. Gitboard is native only; there is no web interface.


Set `GITBOARD_TIMINGS=1` when running from a terminal to log authentication, validated preview (when available), and overview fetch durations to stderr. These durations exclude rendering. On Windows use a debug build for console output.
