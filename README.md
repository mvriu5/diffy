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

Use **+** beside the reviewer avatars to see review status, find a GitHub
username and request a review. Selecting a username sends the request.
Hover over a red reviewer to read the review and inline feedback. Long
tooltips scroll. Hover over the conflict warning to load affected paths.
This optional lookup requires Git 2.40 or newer on PATH. It fetches the
base, head and common ancestor with a partial fetch into a temporary bare
repository and runs `git merge-tree`. Git may fetch additional file contents
as needed. No working tree is checked out. The temporary repository is
removed after the check. Results are cached in memory for one minute.

**Search and commands**

Press Ctrl+K (Cmd+K on macOS) to open the command palette.
With selected note text, the shortcut inserts a link. Add Shift to open search.
Type words in any order, a number like #42, or a repository name.
Use Up/Down to select, Enter to open and Esc to dismiss. The footer arrows
move through pages. Type `>` for commands or `repo:` to limit results to
repositories. **New agent chat** opens the composer and preserves any draft.

Search includes dashboard items, loaded tabs, local notes and chat messages,
mapped repositories and GitHub's recent catalog. The catalog checks up to 30
recently pushed repositories and ten open issues and ten open PRs per repository.
Search terms stay local. If GitHub is unavailable, local results still work.

**Tabs**

Click an issue or pull request title or a repository name to open a full-page
tab. Click elsewhere on a dashboard row to expand it in place. Drag across
the tab strip to preview the new order. Release to place the tab.

Right-click the tab bar and choose **Close all tabs** to close all open tabs.
Reviews with unsent drafts or submissions in progress stay open.

To show two pages side by side, Ctrl+click a second tab (Cmd+click on macOS)
or drag onto the near half of another tab and release when **Release to group tabs**
appears. Drag past its midpoint to reorder instead. Click either title or pane
to focus it. The grouped tab has icons to swap sides and ungroup the tabs.
Pairs move together,
persist across restarts and cannot accept a third tab. Closing one tab leaves
the other open.

Opening the same item again selects its tab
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

**Notes**

Open **Notes** in the sidebar and choose **+ New note** or select an existing
note. Each note opens in its own tab. Press Enter in the title to start
writing Markdown. The editor formats text in place while preserving the
Markdown source. Select text to open the formatting toolbar. Ctrl+B,
Ctrl+I and Ctrl+K apply bold, italics and links to the selection.

- Type `/` at the start of a word to insert a heading, list, task, quote,
  code block, divider or table. Use the arrow keys and Enter, or click a
  suggestion. Escape dismisses the menu.
- Type `@` to find GitHub issues and pull requests by title, repository
  or number. Suggestions include dashboard items, open tabs and the recent
  GitHub catalog used by Chat. Selecting a result clears the query and adds
  one badge below the title. Click the badge to open its tab or the × to
  remove the link. Exports include these links above the note text.
- Right-click a note in the list or open the three-dot menu in the editor
  to pin, unpin, export or delete it. Deletion requires confirmation and
  closes the note’s tab.
- **Import .md** copies a UTF-8 Markdown file into a new note. A leading
  level-one heading becomes the title, otherwise Gitboard uses the filename.
  **Export Markdown** converts compact references to GitHub links. **Export PDF**
  produces a paginated text document. Choose a new filename for each export.

Gitboard saves changes automatically in the local, unencrypted
`notes-<login>.sqlite3` database in the Gitboard configuration directory.
After 400 ms without edits, Gitboard writes the latest version in the background.
**Saving...** disappears when the write finishes. Closing a tab keeps
the note on this device. Quitting or signing out flushes outstanding writes.
If a write fails, use **Retry** before quitting or signing out.

**Actions**

The feed lists up to ten runs with your GitHub login as the actor per repository.
Gitboard checks the 20 most recently pushed repositories first, skips archived
repositories and displays results as they arrive. Open the three-dot menu
beside **My workflow runs** to refresh or load another page of repositories. If a repository fails, its previous results
remain visible. **Retry** fetches only the failed repositories.

While Actions is in the foreground, Gitboard checks repositories with active
runs about every 15 seconds. The full refresh interval increases by one minute
per loaded page. Dashboard sync normally runs once per minute, slows down when
the window is inactive and backs off after repeated errors. **R** refreshes the
current feed manually.

**Review**

PRs with failed checks open on **Pipeline** by default. Failed checks are
highlighted with links to their logs when available. **Changes requested**
opens the history. The **More** dropdown on issues and PRs offers Copy link and, when available, Close issue or Close PR.
Open PRs show **Merge** even when it is disabled. Hover over the disabled
button to see why, for example a missing required review or a merge conflict.
A PR without checks can still be merged if GitHub reports it is ready.
The confirmation dialog warns about pending or failed checks. Gitboard uses
the preferred enabled merge method automatically. Merging or closing a PR
immediately removes it from the dashboard and restores it if the request fails. GitHub enforces branch rules when you confirm.
Diff views render the visible lines as you scroll.

- With an empty search, see up to five recent review requests, with ready PRs ahead of drafts. Use the arrow keys and Enter to start a review.
- Find pull requests assigned to you for review, inspect files and comment on selected lines
- Review progress is stored per account and pull request. Changed files become unchecked when reopened.

The interface is in English. Drafts are held in memory.

## Dashboard and notification preferences

In **Settings → Dashboard**, drag to reorder reviews, assigned work and other
issues. Under **Exclude from dashboard**, add a repository or owner from the dropdown. Only explicit exclusions are listed. Remove an entry with its × button. Recent pushes are always pinned above the list. Only the three sortable sections can be hidden. Exclude an owner or individual repository from the dashboard,
hide drafts, group or hide dependency updates and move blocked issues to the bottom.
Sorting applies within each group. Priority uses the first GitHub project's
single-select `Priority` field (P0–P4 or common English priority names).
Items without a recognized priority follow the ranked items.

In **Settings → Notifications**, choose **Show** and **Sound** independently.
Hover over the sidebar bell to see notifications without leaving the current page.
The popover shows the current list or **All caught up** while Gitboard refreshes
in the background. In the profile popover, hover over a day to see its commit
count for that UTC day. The calendar colors reflect all contributions.
Show controls which events appear in the popover and count toward the unread badge.
All enabled alerts use the bundled **Dusk Samt** tone. Chat completion sounds
are enabled by default and GitHub event sounds start disabled. Gitboard checks
the latest 50 unread GitHub threads and compares successive dashboard refreshes
for failed checks, approvals, change requests and merge readiness on your own
assigned PRs. These local events last for the current session. The first sync
establishes a baseline without playing a sound. Marking all as read affects only
visible entries. Preferences apply across accounts.

## Appearance

In **Settings → Appearance**, choose **System** (default) to follow the OS,
or choose **Dark** or **White** to keep a fixed theme. Changes apply immediately.
Green, Blue, Violet, Orange, Yellow and Pink accents work with both themes.
Older Teal settings use Green. Gitboard saves both choices in the portable file.

## Move settings to another device

1. Open **Settings → Appearance → Show in folder** to locate
   `gitboard-settings.json`. Gitboard creates it beside `gitboard.exe` on
   Windows or beside Gitboard.app on macOS. For a protected installation
   folder, the fallback is the Gitboard folder in the OS configuration directory.
2. Close Gitboard on both devices. Copy the file to the same location on the
   destination device. To keep the destination settings, back up its file first.
3. Start Gitboard. A file beside the application takes precedence over the
   fallback. Existing preferences and accent color migrate on first launch.
   The editor and AI choices migrate when their local profiles load.

The readable JSON file includes dashboard, notification and image preferences,
accent color, editor choice, default AI provider, model names and the agent
full-access switch. Only copy files you trust. Check permissions and repository
exclusions before sharing. Accounts, tokens, local repository paths, worktrees,
notes, tabs and chat history stay on the original device. Connect providers
locally to use their models. Invalid JSON is preserved for manual recovery.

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

## Chat and local agents

1. Enable a signed-in provider under **Settings → AI**.
2. In **Settings → Repositories**, locate a trusted checkout, scan a parent
   directory or clone an `owner/repository` into a selected folder. Gitboard
   recognizes GitHub HTTPS and SSH origins. Git clone and push use the local
   Git installation and its configured credentials. Multiple checkouts of
   the same repository are supported.
3. Open **Chat** or use **Ask AI** on an issue, pull request, repository or
   review. Use the **PR** and **Issue** dropdowns to search your work or
   paste a GitHub URL. The pickers include open items beyond your assignments
   from the selected repository or recent repositories. Selected PRs and issues
   stay in their respective dropdowns. Use `@` for individual issues, pull requests,
   repositories, commits or Actions runs. Manage selected links in **Sources**.
   Drop files onto the chat box, use **+** or paste into the prompt to attach
   UTF-8 files up to 500 KiB or
   PNG, JPEG, GIF, BMP and WebP images. Images are sent as a single PNG frame
   up to 2048 pixels per side and 5 MiB after conversion. New file attachments
   are held in memory and cleared after a successful response. Their names
   remain visible on the message in chat history.
   On Windows, click the microphone to dictate into the current draft. Gitboard
   uses the default microphone and shows live input levels. With local Whisper
   installed, German text appears in phrases and longer phrases get previews.
   Click Stop and wait for transcription to finish before sending. Switching chats
   or opening a dialog stops dictation. Review the draft before sending.
   Gitboard does not save microphone audio.
   You can attach up to eight sources. When a
   source matches exactly one checkout, that folder is selected automatically.
   Check the folder in **Repo** before sending. This dropdown lists local
   checkouts connected in Settings. Select **Clear repository** to work with
   attached context alone. The model dropdown groups models by provider.
4. New chats default to **Agent** and require a connected repository in
   that mode. Choose **Ask** or **Plan** in the mode dropdown for read-only
   work without a checkout. Each conversation remembers its selected mode.
5. Send with **Ctrl+Enter**. The first message opens a tab. Closing it keeps
   the conversation in **Recent chats**. Right-click a conversation to rename,
   delete, pin or unpin it. **Pinned** appears above **Recent chats** and
   persists across restarts. Conversations can run concurrently.
   Claude and Codex stream text and activity updates. Codex requires a CLI
   with the app-server protocol. Hover over activity labels for available
   command or file details during the session. Commands are counted once per
   reply. Hover over the count and click individual commands to expand them.
   These details are not saved.
   Scroll up to pause automatic following and use the down arrow to resume.
   **Settings → Notifications → Chat response complete** controls the tab dot and sound.
   Stop requests interrupt the CLI. Inspect partial edits before retrying.

The **Agents** list at the top of Chat puts conversations that need attention
first, followed by active work and results. After a successful PR creation,
the agent leaves this list until work resumes. Its conversation stays in chat
history and remains linked to the original issue. A small blue dot on the Chat icon
appears while any agent is running. Working chat tabs shimmer or show a spinner
when space is tight.
Open a chat, inspect its worktree changes or follow its pull request directly
from the list. Background worktrees are checked when the agent stops. Open the
changes view for live updates.

**Related work** on an issue shows chats that reference it, including the branch
and actions for available worktrees. A chat started with Build remembers its
origin even if the issue is removed from Sources. When creating a PR in
the same repository, the confirmation shows the `Refs #123` reference that
will be included in the PR description. This reference leaves the issue open.

Click **Build** in an expanded open issue or its tab to start a new Agent
chat with the issue attached. With a connected AI provider and exactly one
matching local checkout, the agent starts implementing and testing immediately.
Otherwise, choose the repository or connect a provider and send the prepared
request with **Ctrl+Enter**. Your existing chat draft stays separate.

**Ask** and **Plan** request read-only operation. **Agent** creates a linked
Git worktree under the local application data directory in
`Gitboard/worktrees`, on a dedicated `codex/gitboard-…` branch. Its starting
point is the last commit of the selected local branch, or the current
branch if the field is empty. Fetch changes yourself if needed. Other
messages in that chat use the same worktree. Codex uses workspace-write
for edits and tests. Claude's normal editing tool list excludes shell
commands. Use the shield to allow **Full access** for the current chat.
**Allow** keeps the draft intact. Click the highlighted shield to revoke
access for future messages. The choice persists with the chat. Under
**Settings → AI**, enabling full access by default hides the shield and
applies to Agent mode in all chats. Ask and Plan remain restricted.
Full access allows commands outside the checkout, including access to network
services, credentials and Git publishing. A worktree separates files and
branches and shares Git metadata with the original checkout. Only grant
access to trusted projects and prompts.

The chat header shows the worktree branch. Hover over it to see the base
and folder. Click the editor icon to open the worktree. The dropdown
remembers the last editor you used.

While an agent works, the chat shows a local preview of up to three changed
files and six changed lines per file. The preview stays in memory for the
session. It reflects the shared worktree, so concurrent manual edits can
also appear. The file tree, diff and side panels scroll independently.

**Changes** lists uncommitted files and line counts. Select a file or
choose **Review & manage changes** to open the worktree's review tab.
The read-only diff refreshes during agent runs and after local edits,
including new non-ignored files. The preview shows up to 2,000 lines per
file and shortens long lines and large patches. Commit includes all
non-ignored changes. Commit, push and opening a regular or draft PR have separate confirmation
steps. Gitboard assigns the new PR to your GitHub account and warns
if GitHub does not confirm the assignment. Opening this tab automatically sends filtered diff excerpts to
the active AI provider for an editable English commit message. Suggestions
refresh when the diff changes until you edit the message. If generation
fails, Gitboard builds a local summary from file names and change types.
**Settings → Repositories** also lists active chat worktrees.
Removing a clean worktree keeps the branch. Deleting a conversation leaves
its worktree and branch on disk.

Chat history, source references, local paths and worktree assignments
are stored unencrypted in the Gitboard configuration directory in
`chat-<login>.json`. Signing out leaves this data in place. Each request
sends the prompt, a bounded recent history and excerpts of the attached
sources to the chosen provider. Changing providers can therefore share
previous messages with another provider. Sources are read again on each
turn. Filtering cannot guarantee that secrets are removed. Check files
and prompts before attaching or sending them.

## Local Whisper dictation on Windows

Run `desktop/windows/setup-whisper.ps1` from PowerShell with 64-bit Python 3.12
on PATH. The script installs dependencies and verifies the multilingual Whisper
Small model (488 MB) beside the release executable. For another portable build,
pass `-AppDirectory` pointing to its folder. Copy the entire `whisper` folder
to reuse it on another Windows x64 PC with the same Python version.

Audio is processed in memory on the device. Only text enters the draft.
Without a model Gitboard uses the installed Windows speech recognizer.
The model is separate from the settings file and is removed by a Cargo clean
when installed under the build directory.

## Optional AI features

Connect ChatGPT (Codex CLI), Claude (Claude Code) or both under **Settings → AI**.
Install each CLI, sign in with your subscription and select **Check and enable**
for each provider. **Make default** selects the provider for new chats and AI
actions. Existing conversations keep their provider. Disconnecting leaves the
CLI signed in. If the default is disconnected, the remaining provider becomes
the default. Gitboard stores the connection choices, default provider and
per-provider model selections in the OS credential store. The portable file also carries the default provider and model names.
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
- **Open in chat** prepares an editable Ask message with filtered log excerpts
  for a failed Actions job or up to three failed jobs in a PR pipeline.
  The PR is attached when you start from its pipeline. Review the excerpts
  for sensitive information before sending.
- **Analyze failure** opens a right-hand drawer. In Actions it uses an excerpt from the selected failed job.
  Gitboard looks among the workflow's 50 latest successes for an earlier run
  on the same branch and event, falling back to the last commit when possible.
  The PR pipeline view uses up to three failed job logs across up to five
  failing GitHub Actions runs and the PR comparison. Analyses are advisory
  and do not modify code or restart jobs.

Each connected provider has a usage ring above Settings. The left arc shows
5-hour usage and the right arc shows weekly usage. When only one limit
is available, it uses the full ring. Hover for percentages and
local reset times or click to open the corresponding provider in **Settings → AI**.
The model dropdown shows both limits. Usage turns yellow at 80% and red at 95%.
Choose another connected provider manually in the model dropdown.
Switching does not send anything until you submit a message. Gitboard checks the
connected providers on startup, after chats finish and every five minutes. Refreshing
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

## Local performance checks

From the desktop directory run `cargo test --locked measure_ -- --ignored --nocapture`
to time dashboard sorting and diff parsing with synthetic inputs, including
repeated cache lookups. These measurements exclude rendering and network time.

## Build from source

Install stable Rust and the native build tools (Xcode on macOS or Visual Studio's Desktop development with C++ workload and Windows SDK on Windows). From the repository root run

```sh
cargo test --manifest-path desktop/Cargo.toml --release --locked
cargo run --manifest-path desktop/Cargo.toml --release --locked
```

The Windows executable is `desktop/target/release/gitboard.exe`. Gitboard is native only; there is no web interface.


Set `GITBOARD_TIMINGS=1` when running from a terminal to log authentication, validated preview (when available), and overview fetch durations to stderr. These durations exclude rendering. On Windows use a debug build for console output.
