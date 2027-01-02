# Diffy user guide

A lean dashboard for your work on GitHub: assigned issues and pull requests, review requests and pipelines at a glance, with live status instead of constant reloading.

[Back to Diffy](../README.md) · [Dashboard](#todos) · [Preferences](#dashboard-and-notification-preferences) · [Chat](#chat-and-local-agents) · [AI](#optional-ai-features) · [Installation](#desktop-for-macos-and-windows) · [Build](#build-from-source)

## Chat without a GitHub account

On the welcome screen, select **Use local chat without GitHub**. If you're
already signed in, open **Profile → Use local chat**. Under **Settings → AI**,
connect a [supported provider](#optional-ai-features). Open **Chat** to ask
a question or choose **Folder** to work with files on your computer.

Diffy remembers the local profile when it restarts. It skips GitHub sign-in
and dashboard polling. Local chats, notes and tabs live in a separate
`local-profile` folder under the Diffy configuration directory. Switching
profiles leaves your worktrees on disk. Finish active tasks before switching.
Choose **Profile → Back to sign-in** to reconnect to GitHub. Your local chats
will be there when you switch back.

The local profile still uses your configured AI providers. They receive the
prompts and context you send. Their credentials and settings are shared
between profiles. Your existing Git and GitHub CLI credentials stay in place.

## Features

### Todos
- Assigned issues and PRs, grouped by repository. Open PRs linked to your assigned issues appear beneath them even in the Issues filter, including PRs assigned to teammates.
- A separate "review requested" section and optional grouping for Dependabot and Renovate
- Live status via GitHub polling: CI, merge conflicts, reviews and comments
- Details right in the row: description, comments, changes (diff with syntax highlighting), pipeline with job logs
- Actions: merge, close, reviews, comments
- Edit project status and sprint (GitHub Projects) and "blocked by" inline. This needs GitHub's project permission: choose **Allow project access** on the dashboard and enter the code on GitHub.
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

### Hatch

Open **Hatch** from the sidebar or command palette. If Hatch is missing, the
page shows a single [Get Hatch on GitHub](https://github.com/mvriu5/hatch)
link. Diffy does not install software or change your Docker context.

On Windows, follow the Hatch setup instructions for Ubuntu on WSL 2. Put
`hatch.exe` next to Diffy or in `%LOCALAPPDATA%\Hatch`. The page uses the
native Hatch namespace exclusively. Docker Desktop and Ubuntu Docker
containers remain separate. Existing Docker selection files are ignored.

Diffy preloads containers, images and volumes. Tools loads on demand.

- **Containers** groups services by Compose project. Start or stop individual
  containers directly, a whole collapsed project, or all containers. Expand a
  row to restart, remove a stopped container or view recent logs. Terminal uses
  Windows Terminal or a Linux terminal emulator and requires /bin/sh in the container.
  Inspect shows mounts, health information when reported by the runtime, and
  masked environment variables. Reveal values displays secrets locally. Close
  details to hide them. Enter an absolute directory and choose List files to
  run `ls -1Ap` in a running container and browse the first 500 entries.
- **Images** supports pulling by name, building from a selected folder and
  inspecting metadata and removing references. Start the Hatch builder before building an image.
- **Volumes** shows disk usage, metadata and attached containers. Unused
  volumes can be deleted after confirmation. After confirmation,
  View files lists up to 300 root entries using a temporary, network-isolated
  BusyBox container with the volume mounted read-only. Hatch pulls the image
  if needed.
  Stop writers before choosing Export TAR. Keep the unencrypted archive
  private. To restore, enter a fresh volume name under Tools and choose
  Import TAR. Use only trusted archives. A failed restore may leave a partial
  volume. These operations use BusyBox 1.37 and never replace existing files
  or volumes.
- **Tools** lets you choose a trusted Compose YAML file for Up, Rebuild or
  Down. Paths resolve from the file's directory. Up creates and starts the
  project. Rebuild builds first. Down removes containers and networks and
  keeps named volumes. Hatch runs as root in Ubuntu. Only open trusted files.
  The last 12 build results from this session appear here with truncated logs.
- The Windows service controls manage Hatch's optional background worker.
  The native CLI still works while the worker is stopped. BuildKit controls
  manage the separate Hatch builder. Start it before building or cleaning
  its cache. Cache cleanup targets the Hatch 2.4.4 tool bundle and dedicated
  BuildKit socket. Clean dangling images affects unused, untagged images.
  Tools also lists networks and supports inspection, creation and removal.

Before uninstalling Docker Desktop, back up its data separately. The Hatch
inventory cannot verify backups of Docker Desktop or Ubuntu Docker volumes.

### Search and commands

Press Ctrl+K (Cmd+K on macOS) to open the command palette.
With selected note text, the shortcut inserts a link. Add Shift to open search.
Type words in any order, a number like #42, or a repository name.
Use Up/Down to select, Enter to open and Esc to dismiss. The footer arrows
move through pages. Type `>` for commands or `repo:` to limit results to
repositories. **New chat** opens the composer and preserves any draft.

Search includes dashboard items, loaded tabs, local notes and chat messages,
mapped repositories and GitHub's recent catalog. The catalog checks up to 30
recently pushed repositories and ten open issues and ten open PRs per repository.
Search terms stay local. If GitHub is unavailable, local results still work.

### Tabs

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

Diffy restores open tabs in order and selects the last active view at
startup. The Diffy configuration directory stores a local, unencrypted
`tabs-<login>.json` file per GitHub account. It contains URLs, titles, review
flags and navigation state. Signing out leaves this file in place. Page
contents load on demand. This file also stores unsent PR review comments,
the selected lines and file, summary, review decision and commit ID. Signing
out leaves drafts on this device for the same account. If the head commit
changes, Diffy moves inline feedback into the summary for you to check
and resets the decision to Comment. Sending or clearing the review removes
the saved draft.

Starting a review opens a separate tab for that pull request. Each review
keeps its selected file, comments and drafts while you switch tabs. Finish
or clear unsent drafts before closing a review tab.
Repository pages show the 30 most recently updated open items of each kind.

Use Ctrl+Tab and Ctrl+Shift+Tab to cycle through tabs, Ctrl+W to close the
active tab and Alt+Left or Alt+Right for history. Press R to refresh. The
external link in the page header opens the item on GitHub.

### Notes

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
  level-one heading becomes the title, otherwise Diffy uses the filename.
  **Export Markdown** converts compact references to GitHub links. **Export PDF**
  produces a paginated text document. Choose a new filename for each export.

Diffy saves changes automatically in the local, unencrypted
`notes-<login>.sqlite3` database in the Diffy configuration directory.
After 400 ms without edits, Diffy writes the latest version in the background.
**Saving...** disappears when the write finishes. Closing a tab keeps
the note on this device. Quitting or signing out flushes outstanding writes.
If a write fails, use **Retry** before quitting or signing out.

### Actions

The feed lists up to ten runs with your GitHub login as the actor per repository.
Diffy checks the 20 most recently pushed repositories first, skips archived
repositories and displays results as they arrive. Open the three-dot menu
beside **My workflow runs** to refresh or load another page of repositories. If a repository fails, its previous results
remain visible. **Retry** fetches only the failed repositories.

While Actions is in the foreground, Diffy checks repositories with active
runs about every 15 seconds. The full refresh interval increases by one minute
per loaded page. Dashboard sync normally runs once per minute, slows down when
the window is inactive and backs off after repeated errors. **R** refreshes the
current feed manually.

### Review

PRs with failed checks open on **Pipeline** by default. Failed checks are
highlighted with links to their logs when available. **Changes requested**
opens the history. The **More** dropdown on issues and PRs offers Copy link and, when available, Close issue or Close PR.
Open PRs show **Merge** even when it is disabled. Hover over the disabled
button to see why, for example a missing required review or a merge conflict.
A PR without checks can still be merged if GitHub reports it is ready.
Drafts and outdated branches offer **Ready for review** and **Update branch**.
The merge dialog warns about pending or failed checks and lets you pick the
method, edit the commit message and delete the branch. **Enable auto-merge**
waits for open requirements. Merging or closing a PR
immediately removes it from the dashboard and restores it if the request fails. GitHub enforces branch rules when you confirm.
Diff views render the visible lines as you scroll.

- Choose **Review next PR** in the command palette to open the most recently updated review request, prioritizing ready PRs over drafts.
- Find pull requests assigned to you for review, inspect files and comment on selected lines
- Click or drag lines to comment. Comments appear below their line, and those without a visible line at the top of the file.
- Tick **Viewed** (`V`) to track progress. GitHub unticks files that change.
- **Split** shows old and new side by side, **Hide whitespace** hides whitespace-only changes, and the blue bars reveal more lines.
- Ctrl+F (Cmd+F on macOS) searches the file or all files.
- **Since my last review** shows only newer changes.
- Edit your own comments in place (Ctrl/Cmd+Enter saves, Escape keeps the draft) and add reactions.
- Change labels and assignees with the pencil in the detail view.

The interface is in English.

Restart failed jobs, a single job or everything, cancel a run, or choose
**Run workflow** to start one manually.

Choose **Diagnose locally** on a failed job in Actions or a failed PR
pipeline to see likely causes, matching log lines and troubleshooting steps.
Diffy fetches filtered excerpts from up to three failed jobs and uses
local rules without contacting an AI provider. The separate **Analyze
failure** action uses AI.

## Dashboard and notification preferences

In **Settings → Dashboard**, drag to reorder reviews, assigned work and other
issues. Under **Exclude from dashboard**, add a repository or owner from the dropdown. Only explicit exclusions are listed. Remove an entry with its × button. Recent pushes are always pinned above the list. Only the three sortable sections can be hidden. Exclude an owner or individual repository from the dashboard,
hide drafts, group or hide dependency updates and move blocked issues to the bottom.
Sorting applies within each group. Priority uses the first GitHub project's
single-select `Priority` field (P0–P4 or common English priority names).
Items without a recognized priority follow the ranked items.

In **Settings → Notifications**, choose **Show** and **Sound** independently.
Hover over the sidebar bell to see notifications without leaving the current page.
The popover shows the current list or **All caught up** while Diffy refreshes
in the background. In the profile popover, hover over a day to see its commit
count for that UTC day. The calendar colors reflect all contributions.
Show controls which events appear in the popover and count toward the unread badge.
All enabled alerts use the bundled **Dusk Samt** tone. Chat completion sounds
are enabled by default and GitHub event sounds start disabled. Diffy checks
the latest 50 unread GitHub threads and compares successive dashboard refreshes
for failed checks, approvals, change requests and merge readiness on your own
assigned PRs. The first sync
establishes a baseline without playing a sound. Marking all as read affects only
visible entries. Preferences apply across accounts.

**Desktop notifications** (on by default) appear while another window is in
front. They cover events with **Show** enabled, completed chat responses and
agents that need a decision. Click one to open its pull request, issue, run or
chat. Several at once become a summary. They are silent; Diffy's own tones
follow **Sound**.

Use **Search settings** or Ctrl+F (Cmd+F on macOS) to find a setting by name or
related word. Use the arrow keys and Enter to jump to it, Esc to clear.

Diffy runs once per user session; starting it again shows the open window.
Window size, position and maximized state are remembered on this device.

## Appearance

In **Settings → Appearance**, choose **System** (default) to follow the OS,
or choose **Dark** or **White** to keep a fixed theme. Changes apply immediately.
Green, Blue, Violet, Orange, Yellow and Pink accents work with both themes.
Older Teal settings use Green. Diffy saves both choices in the portable file.

## Move settings to another device

1. Open **Settings → Appearance → Show in folder** to locate
   `diffy-settings.json`. Diffy creates it beside `diffy.exe` on
   Windows or beside Diffy.app on macOS. For a protected installation
   folder, the fallback is the Diffy folder in the OS configuration directory.
2. Close Diffy on both devices. Copy the file to the same location on the
   destination device. To keep the destination settings, back up its file first.
3. Start Diffy. A file beside the application takes precedence over the
   fallback. Existing preferences and accent color migrate on first launch.
   The editor and AI choices migrate when their local profiles load.

The readable JSON file includes dashboard, notification and image preferences,
accent color, editor choice, default AI provider, model names and the agent
full-access switch. Only copy files you trust. Check permissions and repository
exclusions before sharing. Accounts, tokens, local repository paths, worktrees,
notes, tabs and chat history stay on the original device. Connect providers
locally to use their models. Invalid JSON is preserved for manual recovery.

## Images

Diffy previews Markdown images and HTML image tags in issue and PR descriptions,
history and review comments. Relative paths use the PR head commit or the issue
repository's default branch. The GitHub Contents API is used for repository
files. Some private attachments require a browser session and may not load.

Under **Settings → Appearance**, GitHub image loading defaults to on. External
images require a click unless enabled. Loading them exposes your IP address to
the host. Only HTTPS images on public hosts are supported. Diffy checks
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
2. For a regular chat, type your question in **Chat**. No folder or repository is
   required. For a local folder, choose **Folder** in Chat. The composer shows the folder
   name. Open its menu to see the full path, change folders or clear the selection.
   In **Details**, click the folder icon next to **Local folder** to open it in
   your file manager.
   In a folder without a recognized GitHub origin, **Agent edits files directly**
   in the selected directory. No Git setup is required. Questions and planning requests stay read-only.
   GitHub worktrees and publishing require a connected repository.

   For a GitHub repository, in **Settings → Repositories**, locate a trusted checkout, scan a parent
   directory or clone an `owner/repository` into a selected folder. Diffy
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
   UTF-8 files including CSV (500 KiB), PDF, DOCX, PPTX, XLSX, PNG, JPEG, GIF,
   BMP and WebP. Input files must fit within 16 MiB. Office and PDF imports
   extract text only, without OCR, macros or formula evaluation. Use page
   images for scans. PDFs can have up to 256 pages. The composer indicates
   abbreviated text. Images are sent as a single PNG frame up to 2048 pixels
   per side and 5 MiB after conversion. Names stay in the transcript.

   After a response, open **Attachments** to reuse the last batch from memory.
   **Save copy** keeps extracted text or the converted image in the local,
   unencrypted chat database (5 MiB per conversation). Use **Attach** to
   include it again. Files dropped during a run wait for manual attachment.
   On Windows, click the microphone to dictate into the current draft. Diffy
   uses local TinyASR for German dictation and shows live input levels.
   Click the stop square in place of the microphone to finish. Diffy appends
   the full transcript to your draft once processing completes. Switching chats
   or opening a dialog cancels dictation. Review the draft before sending.
   Diffy does not save microphone audio.
   While an agent works, type or dictate a follow-up and use **Send** or
   **Ctrl + Enter**. Select a different model to queue the message for the
   next run in the same chat. Later messages stay in order and keep the model
   selected when sent. If the run stops or fails, queued text returns to the
   composer. With the same model and no queue, Codex receives the message in
   the active turn. If that turn just
   ended, Diffy continues in the same thread. Claude receives follow-ups
   through its live input stream. In Claude Agent mode with interactive
   permissions, Diffy forwards each follow-up when the current turn
   finishes so the input stream stays open for approvals. Click the rightmost
   square in the message box to stop the agent. Shift-click it to pause a
   live session and Shift-click again to resume.
   Pausing does not stop remote requests already in flight.
   You can attach up to eight sources. When a
   source matches exactly one checkout, that folder is selected automatically.
   Check the folder in **Repo** before sending. This dropdown lists local
   checkouts connected in Settings. Select **Clear repository** to work with
   attached context alone. The model dropdown groups models by provider.
4. Diffy chooses how to handle each regular message automatically. Local
   rules recognize German and English requests for explanations, plans and
   changes. For edits, select a trusted folder or repository. A message that
   needs different access from the running task waits for a new turn.
   Pick a specific model to keep using it, or choose **Auto** in the model
   menu to let Diffy route each new request locally. Auto favors Codex for
   edits, Claude for plans and your active provider for questions. It takes
   reported usage limits into account and can use a smaller model for short
   questions without attachments. Routing itself makes no model call.
   **Auto can share conversation history, attachments and project notes with
   either connected provider.** Choose a specific model to keep the chat
   with one provider. Changing the provider in
   a conversation shares its context with the new provider on the next send.
   Chat-specific permissions reset. Check global full access separately.
5. Send with **Ctrl+Enter**. Chats share one **Chat** tab. Select another
   conversation in the chat sidebar to switch without losing a draft or
   stopping a background task. Closing the tab keeps the conversation.
   Claude and Codex stream text and activity updates. Codex requires a CLI
   with the app-server protocol. Hover over activity labels for available
   command or file details during the session. Commands are counted once per
   reply. Hover over the count and click individual commands to expand them.
   **Before queue** sends a correction to the current model ahead of queued
   work. Claude can still wait for the current turn to finish. If a response
   contains a question or decision card, queued work waits for your answer.
   Scroll up to pause automatic following and use the down arrow to resume.
   **Settings → Notifications → Chat response complete** controls the tab dot and sound.
   **Awaiting delivery** counts live messages until the provider acknowledges
   them. On failure, stop or restart, Diffy puts unconfirmed messages at the
   start of your draft. Check the response and local changes before resending.
   A provider may have acted on a message before acknowledgment arrived.

   **Stop** interrupts the CLI and targets its Windows job or macOS process
   group. Detached processes and remote requests can continue. Inspect
   partial edits before retrying. Active runs have no fixed duration limit.
   Diffy stops at 1 MB of streamed answer text. For CLI failures, Diffy
   shows troubleshooting hints without copying raw diagnostic logs into chat.

### Temporary questions

Turn on **Temporary chat** on the welcome screen before sending the first
message. The switch is also available for new project chats. Temporary chats
stay out of the sidebar and the saved conversation history. Diffy keeps
them in memory until exit or a profile change. Drafts are excluded from
restore. Temporary chats are read-only and skip shared notes. The selected
provider still receives your question and any attached sources.

### Chat commands

Type `/` to browse commands. Choose one, fill in the arguments and send with
**Ctrl+Enter**. Commands such as `/tools` and `/context` run locally.

| Command | What happens |
|---|---|
| `/review` | Ask for a read-only review of local changes. |
| `/status`, `/agents` | Show run details or the provider's workers. |
| `/fork`, `/edit`, `/retry` | Branch with a snapshot of the visible transcript, edit the last prompt or run it again in a branch. |
| `/temporary [question]` | Open a read-only chat held in memory until exit, deletion or profile change. Providers still receive your messages. |
| `/side [question]` | Ask about the current chat in a temporary branch while work continues. |
| `/return [note]` | Copy the side answer or a note into the original chat's draft. This can save the copied text in a regular chat. Review it before sending. |
| `/history on` | Save bounded, filtered tool details for future replies in the local database. Output can still contain private data. Use `/history off` to stop saving or `/history clear` to remove existing output from this chat. |
| `/goal <text>` | Keep the goal in subsequent prompts. Use `/goal clear` to remove it. |
| `/tasks add <steps>` | Add one step per line. Use `/tasks import` to copy the last provider plan or `/tasks next` to prepare the first unfinished step as a draft. |
| `/tasks done 1` | Update a step by number. Other actions include start, approve, skip, reset, edit, move and remove. Task approval grants no tool permissions. |
| `/workspace add <absolute folder>` | Register an additional reference directory. Only the primary workspace is editable. |
| `/workspace include 1 src/main.rs` | Read and share the selected file on subsequent runs, up to 16 files and 64 KiB total. Use exclude, remove or clear to change the scope. |

Diffy periodically saves partial answers during active runs. After an interruption
check the draft and inspect local edits before retrying. The last few seconds
of streaming output may be missing.

**Conversation context.** Send `/context` to see how much history fits in a
fresh request, how many older messages are condensed or omitted, and the
number of sources. The estimate uses characters before you type the
next request. Provider token usage appears in **Details** when available.

Diffy keeps complete recent exchanges within 36,000 characters including the
new question. For longer chats it also sends excerpts of the opening task
and recent older messages. **Reply to message** includes up to 8,000 characters
of the selected message with the next request, even when the message would
otherwise be outside the recent history.

Use `/compact` to condense the conversation so far into local excerpts on
the next run. The original transcript stays intact. Use `/compact reset`
to return to automatic selection. Neither command calls a model.

**Saved notes.** Use `/memory` for help. These examples replace the note in
each scope. Leave off the text to review and edit the existing note in the
composer. Use `/memory clear project` to remove the project note, or specify
another scope to clear it.

- `/memory personal Use metric units.` applies across this account.
- `/memory project Run pnpm test before submitting.` applies to the selected
  repository across checkouts, or to the selected local folder.
- `/memory knowledge The preview server runs on port 4173.` stores up to
  12,000 characters of project reference material. Other notes allow 3,000 each.
- `/memory chat Compare only the Windows builds.` stays with this conversation
  and branches created from it.

Notes are stored unencrypted in the chat database and sent to the selected
provider on matching requests. Keep credentials out of them. Scheduled and
temporary chats skip shared notes. Temporary chat notes stay in memory.

**Project facts.** Tell Diffy in a regular project chat what to remember.
For example, write “Remember that tests use SQLite” or “Bitte merk dir,
dass wir pnpm nutzen.” Diffy saves the fact locally and includes it in
future chats for the same repository or folder. Short declarations such
as “We use pnpm” and “Entscheidung: Wir nutzen SQLite” also work. Local
rules recognize English and German phrases in user messages only.

Use `/memory facts` to review saved facts, `/memory facts edit 1` to edit
the first fact by ID or `/memory facts remove 1` to remove it.
Each project holds 24 single-line notes of up to 320 characters each.
At capacity, remove a note before adding another.

On editing runs, Diffy also checks the current workspace root for familiar
manifests, lockfiles, packages and scripts. It sends recognized names such
as `Cargo.toml`, `react` or `test` as temporary context. This check never
runs scripts or copies their contents.

Project facts use the same unencrypted local storage and sharing rules as
saved notes. Keep secrets out of messages. Temporary and scheduled chats
skip it. Use `/memory facts clear` to erase the notes. Earlier messages and provider
transcripts remain intact. New declarations can still become notes.

**Native sessions.** By default Diffy rebuilds context locally. Use
`/session on` to let a supported CLI retain a separate transcript for this
chat and resume compatible runs. Changing provider, model, workspace, mode
or permissions starts a new session. Use `/session` to check the setting,
`/session reset` to start fresh or `/session off` to disable it. Resetting,
disabling or deleting the chat leaves earlier CLI transcripts in place.

**Parallel research.** Send `/research Why did this build fail?` to run two
independent read-only chats. One gathers evidence and the other checks for
counterexamples and limitations. Your selected model combines their reports
in the original chat. This uses three model requests. No repository is required.
For current web sources, enable `/web on` in that chat first.

For up to eight perspectives use `/research --agents=6 Compare these options`.
More readers increase provider usage. With `/research mixed --agents=4 …`,
readers alternate between providers and the original model summarizes.

Use `/research mixed Why did this build fail?` to give the second task to the
other connected provider. Both Codex and Claude receive the question, shared
conversation context, sources and attachments. The first provider also receives
the second provider’s report. Use plain `/research` to keep all three requests
with the selected provider. For research, you can also explicitly ask for
“subagents” to let the model propose two to eight read-only tasks.

**Parallel changes.** In a regular Agent chat, attach PRs or paste their GitHub
links and describe the shared change. For example, “Split these four PRs into
separate chats. Update the test fixtures in each and run the affected tests.”
The agent can also split independent tasks on its own. A batch supports two to
eight chats. With multiple PRs the parent coordinates in read-only mode.
Each child starts from its own PR head in a separate worktree, with the parent
conversation, shared attachments and its assigned PR. Local uncommitted changes
and per-chat full access do not carry over. Connect each repository first.

**Following a group.** Open a child from its tab or the status list to inspect
its work, answer questions or stop it. The parent waits for replies and approvals
before summarizing. A stopped or failed child is marked in the report.
Long reports may be shortened. Open the child for its full answer.
After a restart or a failed summary, use **Summarize** to combine available
results. **Cancel group** stops outstanding runs and leaves the chats available.
Review and publish each worktree separately.

**Chat** in the main sidebar returns to the last conversation. Use **+**
next to the collapse arrow to open the composer, including any unsent draft.
Use **+** beside a project chevron to start an independent chat in that project.
Type `/new` or “Erstelle einen neuen Chat” to reuse the current project.
Use `/new general` or “Erstelle einen neuen Chat ohne Projekt” for a standalone
conversation. In `/new Login: Check session expiry`, Login names the chat and
the text after the colon becomes an unsent draft. In the repository picker,
filter by name, press Tab to highlight the first match and Enter to select it.
Shift+Tab and the arrow keys move through the choices. Escape closes the list.
Child chats appear under their parent with their own task titles.
Archiving a parent keeps its active children visible.

The chat sidebar stays available across tabs. Click the folder icon next to **+**
in **Chats**, enter a project name and optionally choose a working folder.
Click **Create project** or press Enter. The project stays visible even when empty.
Use **+** on its heading to start a chat in the selected folder or a plain chat
if you skipped folder selection. Automatically grouped folders appear only
while they have unarchived conversations. Projects appear
in order of recent activity until you drag a project heading onto another
to set a custom order. **Chats** and **Archived** stay at the bottom.

Drag a conversation onto a heading or right-click it and choose **Move to…**.
This only changes the sidebar grouping. The working folder, repository and
agent permissions stay the same. Moving an archived conversation restores it.

Right-click a project heading to edit its display name or choose an icon.
Press Enter or click the checkmark to save the name. **Remove from sidebar**
moves its chats to **Chats** without changing files or repository links.
Right-click one of those chats and choose **Restore project** to bring it back.

Drag the right edge of the chat list to resize it. Collapse it with the
arrow and reopen it from the chat header. In narrow windows the list slides
over the page. Diffy remembers the width, folded groups and project
customizations per profile.

Right-click a conversation to rename it, archive or restore it, delete it,
view changes or open linked issues and pull requests. Switch chats in the sidebar.
Each conversation retains its scroll position. The tab strip and Ctrl+Tab
are reserved for other views such as files, changes and pull requests.

Running tasks show their current step, and a dot identifies unread replies.
Hover over a chat for its full title, status and available worktree details.
The main Chat icon shows a dot for a running agent or unread replies.

When an agent needs Bash permission or sends a decision card, Diffy
requests foreground focus and opens the waiting chat, even if the window
was hidden. Windows also flashes its taskbar button. If you're already
working in another Diffy tab, use the alert to switch to the chat.

Closing the last window while a chat or a Git action in Chat is running keeps
Diffy in the background. Launch Diffy again on Windows or click its Dock
icon on macOS to return to the live session. If the window stays closed,
Diffy exits once all sessions finish and the history is saved. Click the rightmost
stop button to interrupt an agent. Force quitting or shutting down the computer interrupts
background work.

**Related work** on an issue shows chats that reference it, including the branch
and actions for available worktrees. A chat started with Build remembers its
origin even if the issue is removed from Sources. Once the agent starts,
Diffy sets the issue to **In Progress** in its first active GitHub Project.
A successful worktree push moves the issue and any matching open PR to
**In Review**. A PR created later joins the issue's project at **In Review**.
These updates require matching status options and project write access.

The recent push banner pre-fills the editable PR title from the linked
issue and shows its number and title in a read-only row. Diffy adds
`Closes #123` to the PR description so merging into the default branch
closes the issue. The overview groups the PR under its issue. For older
PRs without explicit links it also recognizes branch names such as
`feature/452-login` and `fix/453-timeout` in the same repository.

On an open PR, **Build changes**, **Fix merge conflicts**, and the combined
action open an editable Agent prompt. Choose a model and press **Send** or
**Ctrl + Enter** to start. **Build changes** uses the current review requests
and unresolved inline feedback. The worktree
starts at the PR head. **Fix merge conflicts** resolves only the conflicts
and leaves review feedback open. When both conflicts and feedback are present,
you can also choose **Fix conflicts & build changes**. The Agent resolves the conflicts first
and finishes the merge locally with the restricted Agent tools. It then
addresses review feedback in the same worktree. Choose **Commit and Push**
for remaining edits or **Push** for an already committed merge.
In the push confirmation, select individual fixes the agent reported as
complete to resolve those threads on GitHub. All start unchecked. Check the
diff first because the agent can be mistaken. After pushing, Diffy skips
outdated or edited threads, new replies, and PRs whose head changed.

In an Agent Review draft, **Review again** runs the original request in
a new read-only chat against the latest PR head. The earlier draft stays
intact. Incomplete drafts cannot be submitted directly.

Click a red reviewer avatar and choose **Re-request review** to ask again.
When Diffy detects a new head commit on your own PR, it automatically
re-requests reviews from people whose requests for changes are still outstanding.
Already pending reviews are skipped.

Click **Build** on an open issue without a linked PR to start a new Agent
chat with the issue attached. Diffy preselects the repository when exactly
one local checkout matches. Review the prompt, choose a model and send with
**Ctrl + Enter**. Your existing chat draft stays separate.

For changes in connected repositories, Diffy creates a linked
Git worktree under the local application data directory in
`Diffy/worktrees`. Issue builds use names like
`feature/452-test-login-and-recovery-pages` or `fix/453-login-timeout`.
Diffy checks the issue type, labels and title for bug reports. If a
local or tracked origin branch already uses the name, Diffy appends
`-2`, `-3` and so on. For older unpublished issue branches, choose
**Use issue branch name** in **Review Changes**. Other chats keep the
`codex/diffy-…` naming scheme. **Build** on an issue fetches the selected
branch from `origin`, using GitHub’s current default branch if left blank.
Diffy fetches again before pushing and opening the PR. If the issue
branch is missing commits, ask the agent to merge the updated target branch
and rerun checks before trying again. Your local base branch stays unchanged.
Other new chat worktrees use the selected local branch or the locally
tracked default branch. Follow-up messages reuse the same worktree.

Use the panel icon at the top right of a conversation to open its sidebar.
Drag the left edge of the sidebar to resize it. **Changes** shows a scrollable live diff.
Use the arrow beside a file to fold its diff, or **Collapse all** to show only filenames and counts. Select a filename to review it.

**Preview** shows websites and editable artifacts. On Windows, select an HTTP or HTTPS link
in chat to open it in the embedded Microsoft Edge WebView2 browser. Use **↗**
to open the current URL in the default browser. The browser runs the site's
JavaScript. On other platforms, links open in the default browser.

Choose **Capture** in the Windows browser toolbar to attach a screenshot
of the visible page to the composer. Review the image before sending.
For a local server with an explicit port, Diffy also checks the viewport
size, horizontal overflow and broken images and reports the counts locally.

Use `/artifact` to open the last completed answer in **Preview** or reopen
the artifact already in this chat. Use `/artifact last` to import a newer
answer or type `/artifact` followed by your own Markdown or fenced code.
Diffy extracts a single fenced code block and preserves a reply with
multiple examples as Markdown. On Windows, HTML and SVG previews disable
scripts and restrict external resources. Other platforms show the source.

Select the pencil to edit the source, then **Save version**. The arrows
move through the last 16 versions in this chat (up to 128 KiB each).
Use **Export** to save the selected source to a file, or the paperclip
to attach it to your next message. Opening and editing are local actions.
Exported HTML may run scripts if opened in a browser.

Charts, tables, reports and interactive cards stay in the conversation.
Answer buttons append to the composer so you can edit before sending.
Codex and Claude can stream a fenced `diffy` block in assistant text.
The first line names the card and each subsequent JSON line adds a component.
Reusing an ID replaces the card in the current response. Earlier replies
keep their original content.

To show a website automatically on Windows, the agent sends a top-level
`web` component with the working URL and sets the block's `target` to
`"preview"`. Other components in the block stay inline. Markdown links only
open when clicked. Closing the panel keeps it closed for subsequent updates
to the same ID during that run.

Opening a local preview with an explicit port in an Agent chat checks whether
the server is listening. If it is offline, Diffy waits for any current run
and asks the connected agent to start the server in the verified worktree.
This separate request uses the chat's model and access settings and may incur
usage charges. The preview loads automatically when the port opens. If startup
fails, use **Retry**. Read-only runs never start a server.

On Windows, automatically started preview processes belong to their chat.
Switching conversations, switching tabs or closing the preview keeps them
running. Closing the tab displaying the chat, deleting the chat or exiting
Diffy stops them. Already running servers stay under their original owner's control.

```diffy
{"id":"verification","title":"Verification","target":"inline"}
{"type":"stats","items":[{"label":"Passed","value":12,"tone":"success"}]}
{"type":"steps","items":[{"label":"Build","state":"done"},{"label":"Tests","state":"running"}]}
```

### Schedule recurring edits

Select **Codex**, **Claude** or **Auto** in a regular repository or folder chat.
Use `/schedule agent`, the maximum number of starts, the cadence, comma-separated
relative file paths and your task. For up to 20 mornings, for example, send

```text
/schedule agent 20 daily 09:00 src/parser.rs,tests/parser.rs Add missing parser edge cases to the tests.
```

The same `in`, `every`, `daily` and `weekly` formats and schedule controls
below apply. Keep Diffy open. Use `/schedule list` to see the remaining starts.
Manual runs, interruptions and failures count toward the limit. Recreate
any old dollar-based edit schedules to choose a run limit and an account.

Diffy uses the existing signed-in CLI subscriptions. Each run sends the task
and listed files to the selected provider. With **Auto**, either connected
provider can receive them. Keep secrets out of the selected files. Diffy
skips chat history and project facts for scheduled edits. No API key is
required. Each run consumes subscription usage. Diffy waits when the
account reports an exhausted quota. Usage reports can be delayed or
unavailable. The run limit cannot enforce a billing cap. Check your account
settings if you have enabled paid overages.

A repository gets a separate worktree reused on later runs. Local folders
are edited directly. Use up to 12 UTF-8 files (100 KB each, 200 KB total)
with slash-separated paths without spaces. A file can be created if its
parent exists. Diffy checks for concurrent changes and applies exact
single-match replacements. Each file is replaced separately. Inspect
the diff after errors as some files may already have been saved.
The model cannot run shell commands, run tests, push or deploy.

### Schedule a read-only chat

Choose a model and, if needed, a folder or GitHub sources. Send a command
in a regular chat to create a separate read-only conversation for the results.
Each run uses the selected provider and counts toward its usage limits.
With **Auto**, Diffy chooses among connected accounts at each start.
A specific model keeps the schedule with that provider.

| Command | When it runs |
| --- | --- |
| `/schedule in 30m Summarize open PRs` | Once in 30 minutes |
| `/schedule every 2h List open issues` | Every two hours |
| `/schedule daily 09:00 Review recent changes` | Every morning at 09:00 local time |
| `/schedule weekly mon 09:00 Summarize open issues` | Every Monday at 09:00 local time |

Use `m`, `h` or `d` for minutes, hours or days and `mon` through `sun` for weekdays.
Use `/schedule list` to see the schedule numbers and next runs. For example,
`/schedule open 2` opens the second schedule. Use `/schedule pause 2`,
`/schedule resume 2`, `/schedule run 2` or `/schedule cancel 2` to control it.
You can omit the number inside its chat. Running a one-time task early uses
its scheduled occurrence. Cancelling prevents future runs and keeps the
conversation. Stop a running response separately. Deleting the scheduled
chat also removes its schedule.

Keep Diffy open, including in the tray, with the provider connected. Diffy
combines missed runs into one when it becomes available again. A draft,
unanswered question, attachment or current run delays the next run.
Changing the model, data sources, tool permissions or workspace blocks
automatic runs until you restore the original settings. Schedules use
default tools and start without the original conversation history.
Create them outside temporary chats, without file uploads, additional
workspace folders or task lists.

### Software Factory

Hold **Shift** and click Pip in the upper left to open the Software Factory tab.
Pip wears a hard hat while agents are active. The badge includes agents waiting
for input. A regular click still makes Pip jump.

Each active agent has a desk and a colored Pip mascot. The office switches
between daylight and evening lighting at 7 am and 7 pm local time. Finished
agents can walk to the coffee machine. Hover over a character to see up to
six recent steps. Dotted lines connect
subagents to their coordinator. Double-click to open the chat. For a provider
subagent, this opens the chat that started it. Finished chats stay visible for
90 seconds. The wall display reflects the latest run in the Actions feed.

Select **Demo** to explore the office with eight sample characters. Select
**Exit demo** to return to live activity. The demo starts no agent sessions.

![Software Factory demo with eight agents and two teams](images/software-factory-demo.png)

### GitHub in chat

Ask “Which issues are open in code0-tech/sculptor?” or “Show open PRs” with
a project selected. Diffy uses the signed-in GitHub account to read current
results before the model replies. The chat can also use an attached repository,
a unique known project name or a reference such as `#446`. Ask “Show my repos”
for repositories available to your account.

Direct lists appear as inline cards. Select a card to open its GitHub page.
Lists show up to 25 recent results per category and the total count. For
more specific questions, the assistant can choose relevant cards from those
results. Diffy sends the matching metadata (including private repository
names and item titles) to the selected AI provider, never the GitHub token.
Missing permissions and failed requests do not count as zero open items.

### Finding messages and saving work

In an open chat, use **Ctrl+F** or **⌘F** to search messages, code, tool
steps and available output. Enter and Shift+Enter cycle through matching
messages. Escape closes search. The minimap in long conversations highlights
errors and decisions.

In a long conversation, hover over the colored marks on the right to preview
a question and its answer. Click a mark to jump to the message.

Hover over a message for **Copy message**, **Branch from here** and
**Reply to message**. Reply keeps the current draft and adds a preview of the
original message. Click the preview to jump to the original, or use **×** to
remove the reference before sending. Select text to quote just a passage or
attach it as a removable **@selection** chip.

### Interactive chat cards

Try “Compare the last
four build times in a chart, then let me select which optimizations to try.”
The agent can combine components in one card, including inside tabs, columns
and accordions. The following example uses illustrative data.

```diffy
{"id":"build-times","title":"Build time","target":"inline"}
{"type":"graph","kind":"area","unit":"s","labels":["Mon","Tue","Wed","Thu"],"series":[{"label":"Cold","values":[24,21,23,17]},{"label":"Cached","values":[9,8,7,5]}]}
{"type":"benchmark","items":[{"label":"Cold build","before":24,"after":17,"unit":"s"}]}
{"type":"multiselect","text":"Investigate next","items":["Dependency cache","Parallel jobs","Bundle size"]}
```

| Cards | How to use them |
| --- | --- |
| `architecture`, `codeexplorer` | Follow links between components or expand a symbol and select its location to inspect nearby project source. |
| `database`, `datagrid` | Follow table relationships, sort and filter the supplied rows, then export the visible rows to CSV. These views use data in the answer. |
| `controls`, `palette` | Adjust appearance in a sample, preview changes on an open local Windows preview page, or draft a change request. Copy colors and compare their contrast on black and white. |
| `form`, `package` | Fill in required fields or review a dependency and draft an installation request. Send the draft to involve the agent. |
| `api` | Review the method, URL and JSON before clicking **Send**. This sends a real request from the desktop, independently of agent permissions. Redirects are disabled. The response viewer reads up to 32 KiB. |
| `graph`, `chart`, `progress` | Hover over a category to read its values. Graph kinds include `line`, `step`, `area`, `bar`, `stacked`, `waterfall` (one series of deltas), `scatter` (categorical points), `heatmap`, `pie` and `donut`. Use `chart` for horizontal bars. |
| `filetree`, `testresults`, `terminal`, `diagnostics`, `dependencies`, `benchmark` | Collapse folders and errors, copy captured output or source locations, and compare versions and measurements. Set `higher_is_better` for throughput. |
| `ask` | Click an option to send its text directly. Your draft stays in the composer. If the answer is still streaming, Diffy sends your choice as soon as the response finishes. |
| `multiselect`, `checklist`, `choicecards`, `comparison`, `approval`, `actions` | Select options or draft decisions. Review and send the draft to respond. Buttons never execute the displayed command. |
| `image`, `gallery`, `imagecompare`, `designvariants` | Use relative PNG, JPEG, GIF or WebP paths inside the active worktree or project. Select thumbnails, drag the divider or choose a design. |
| `devicepreview` | On Windows, switch the embedded browser between approximate 390, 768 and 1440 CSS pixel widths using zoom. Other platforms open the URL in the default browser. |
| `sequence`, `timeline`, `kanban`, `accordion` | Follow messages between actors, group tasks by status or expand nested cards. |
| `repository`, `issue`, `pullrequest` | Open the repository file browser, issue or pull request in a Diffy tab. |
| `pipeline`, `gitgraph`, `docker`, `agentstatus` | Inspect snapshots provided by the agent or expand attached logs. |
| `commit` | Edit and copy the proposed message. With an active worktree and an empty commit draft, transfer it to Changes for review. |

The [agent guide](../desktop/src/native/chat/components.rs) contains a JSON
example for every component. Each block accepts up to 32 components including
nested children and 64 KiB of text. Graphs accept 2–64 labels and up to four
equally sized series. Pie and donut charts accept one nonnegative series
with a positive total and up to eight slices. Interactive selections and
edits are local to the current session.

**Sub-agents** shows tasks and status updates reported by the provider for
the current or most recent run. **Details** shows model, permissions, workspace,
and token counts when available. Run statistics are hidden in the conversation.
Tool details stay in memory unless
you enable `/history on`.

On Windows, Diffy uses the standard offline Codex workspace-write sandbox
for restricted editing. This avoids changing firewall proxy ports for each
worker. For dependency downloads, use `/approvals on` to let Codex request
permission for individual commands.
On other platforms, restricted Codex editing uses a workspace-write permission profile with network
access to `registry.npmjs.org` for dependencies. This requires a Codex CLI
with named permission profiles and network proxy support. Private registries
and downloads from other hosts are outside this allowlist.
If you explicitly request a commit or push, the agent can use Git in an
existing repository. Name the target branch when requesting a push to main.
For a Codex editing task mentioning a commit or push, Diffy enables interactive
permission requests for that turn, even if the chat normally has approvals
off. Review the command and destination before granting access.

Claude Agent mode allows
specific Bash commands for type checks, lint, tests and Git inspection.
When Claude asks for Bash permission, Diffy shows the command and working
directory above the composer. Choose **Allow once**, **Deny** or
**Allow command for this chat**. The last option remembers the exact command,
execution options and working directory in this chat until Diffy exits.
**Full access for this chat** immediately approves pending and future Bash
commands and enables full access for later Agent messages until you revoke it
with the shield. Neither type of chat approval carries into child chats.
Project scripts run with your user permissions. Only run trusted projects.
On Windows, Diffy gives the agent process a Git safe.directory entry
for its verified worktree and prefers Git Bash when installed.
In Agent mode without Full access, ask Codex or Claude to fetch a branch
such as `main`. Diffy verifies the worktree and the connected GitHub
origin, then uses local Git credentials to update only `origin/main`.
This leaves local branches, working files and `FETCH_HEAD` unchanged.
To check merge conflicts, the agent can compare two fetched origin branches
with `diffy_merge_tree`. Diffy reads the shared objects and writes merge
results to a temporary bare repository. The preview uses Git's default merge
drivers and leaves the index, branches and working files unchanged.
When asked to merge, the Agent can use `diffy_merge_start` to merge a
fetched origin branch into the clean chat branch. A PR conflict task already
has its merge prepared. The Agent edits conflicts in the worktree and calls
`diffy_merge_finish` with the exact unmerged paths. Diffy checks the
parents and conflict markers before committing the staged merge locally.
Unrelated unstaged files stay out of the commit. Push remains a separate action.
Read-only runs and previews do not receive these tools.

Use the shield to allow **Full access** for the current chat.
**Allow** keeps the draft intact. Click the highlighted shield to revoke
access for future messages. The choice persists with the chat. Under
**Settings → AI**, enabling full access by default applies to editing tasks
in all chats. Questions and plans remain restricted.
Full access allows commands outside the checkout, including access to network
services, credentials and Git publishing. A worktree separates files and
branches and shares Git metadata with the original checkout. Only grant
access to trusted projects and prompts.

### Tool permissions by chat

Send `/tools` to inspect a conversation's settings. Change them between
runs with the commands below. Replace `on` or `trust` with `off` to disable
one setting, or use `/tools reset` to reset these settings together.
The shield and permissions already granted for specific Bash commands
are separate. Tool availability depends on your CLI, account and policies.

| Command | What it enables |
| --- | --- |
| `/web on` | Live Codex web search or Claude WebSearch and WebFetch. Search queries can leave your device. Diffy asks for inline source links. |
| `/subagents on` | Native provider subagents. These use additional tokens and differ from Diffy's separate research chats. |
| `/instructions on` | Codex project guidance or the Claude worktree's root `CLAUDE.md` file. Diffy's Claude import accepts regular UTF-8 files up to 32 KiB. |
| `/approvals on` | Interactive questions, Codex requests to exceed sandbox permissions and individual Claude edit and shell prompts. Full access still takes precedence. |
| `/skills trust` | Agent mode can use installed skills. Codex controls which installed skills it exposes. |
| `/mcp trust` | Agent mode can load configured MCP servers. No server or credentials are installed. |
| `/browser trust` | After enabling MCP, allow Claude in Chrome or request checks with an already configured Codex browser MCP server. |

Before enabling trusted integrations, review the project and installed
extensions. They may run local code, load additional project guidance or
access signed-in services. An MCP server can expose browser tools
independently of the browser setting. Use `/mcp off` to disable both
integrations for subsequent runs. Turning a setting off does not undo work
or remove information already sent to the model.

When the provider asks a question, select an option or type an answer in
the composer and click **Reply with draft**. **Skip** dismisses the request.
Diffy declines Codex secret prompts and unsupported MCP forms. Inspect the
scope and path shown on each approval card. Some requests apply to the
whole turn or session. Ordinary operations within the Codex sandbox can
still proceed without prompting.

The **Details** tab shows the branch, base and worktree folder.
Click the editor icon in the chat header to open the worktree. The dropdown
remembers the last editor you used.

While an agent works, the chat shows a local preview of up to three changed
files and six changed lines per file. The preview stays in memory for the
session. It reflects the shared worktree, so concurrent manual edits can
also appear. The file tree, diff and side panels scroll independently.

**Changes** lists uncommitted files and line counts. Select a file or
choose **Review & manage changes** to open the worktree's review tab.
The read-only diff refreshes during agent runs and after local edits,
including new non-ignored files. The preview shows up to 2,000 lines per
file and shortens long lines and large patches. **Commit and Push** includes
all non-ignored changes in one confirmation. If the push fails, **Push**
retries the saved local commit. Existing PRs update their own branch.
After pushing a new branch, choose **Open Pull Request** or **Create draft PR**.
Diffy assigns the new PR to your GitHub account and warns
if GitHub does not confirm the assignment. Opening this tab automatically sends filtered diff excerpts to
the active AI provider for an editable English commit message. The subject
uses `feat(scope): description` or `fix(scope): description`, for example
`fix(auth): reject expired tokens`. Suggestions refresh when the diff changes
until you edit the message. If generation fails or the format is invalid,
Diffy builds a local summary from file names and change types. Local
suggestions use `feat` when any file was added and `fix` otherwise. Check
the type before committing, since file status alone cannot identify a bug fix.

On an open PR, choose **More → Start review** to review the diff manually.

**Settings → Repositories** also lists active chat worktrees.
Diffy automatically removes clean, Diffy-created worktrees when you
delete their chat or merge their linked PR. Dashboard sync also checks for
merges made elsewhere every five minutes. Closing a PR without merging it
does not trigger cleanup. Local branches and connected checkouts are kept.
Diffy skips busy chats and keeps worktrees with local changes, untracked
or ignored files (including `.env` and `node_modules`), or commits it cannot
verify as the starting commit or the last push. If cleanup is skipped when
you delete a chat, the files remain on disk for manual cleanup.

Chat history, unsent messages, source references, local paths and worktree
assignments are stored unencrypted in the Diffy configuration directory in
`chat-<login>.sqlite3`. Diffy imports an existing `chat-<login>.json` once and
leaves that file unchanged. It still contains old chats, so delete it yourself
when you no longer need it. Unsent text survives a restart. Queued messages
return to the composer and are never sent automatically. Attached files must be
added again. Signing out leaves this data in place. Each request
sends the prompt, a bounded recent history and excerpts of the attached
sources to the chosen provider. Changing providers can therefore share
previous messages with another provider. Sources are read again on each
turn. Filtering cannot guarantee that secrets are removed. Check files
and prompts before attaching or sending them.

## Local TinyASR dictation on Windows

Run `desktop/windows/setup-tinyasr.ps1` from PowerShell. It verifies and installs
the [TinyASR](https://github.com/dkaraush/tinyasr) German/French model, Silero
voice activity detector and license beside the release executable (about 33 MiB).
For another build, pass `-AppDirectory` pointing to its folder. Copy the entire
`tinyasr` folder alongside Diffy for portable use. Python is no longer required.

Click the microphone to start. Diffy uses the default Windows input device and
shows German speech directly in the draft. Words may change as more context
arrives. Click Stop to finalize the text without sending it. Editing the live
dictation stops recording and keeps your edit.

Diffy loads the model on demand and releases it after each recording. Recognition
runs inside Diffy with no separate server or cloud fallback. Audio stays in
memory. Sending the draft shares its text with the selected chat provider.
The model is separate from the settings file and is removed by a Cargo clean
when installed under the build directory.

## Optional AI features

Connect ChatGPT (Codex CLI), Claude (Claude Code) or Grok (Grok Build) under **Settings → AI**.
For Grok, choose **Install Grok Build**. Diffy uses npm (included with Node.js) to install a private copy. You can also [install the CLI separately](https://github.com/xai-org/grok-build) and select **Check again**.
Choose **Sign in with Grok** to use OAuth. Diffy checks the login and model list with `grok models`.
Grok streams responses and queues follow-ups for the next turn. Grok Build versions with `grok usage --json` show weekly usage and reset time. Interactive tool approvals are unavailable.
In Agent mode, Grok can edit files. Shell commands require Full access.
If Claude Code is missing on Windows, choose **Install Claude Code** to install
it for your account with WinGet. On macOS or if WinGet fails, open the
[installation guide](https://code.claude.com/docs/en/setup) and select
**Check again** in Diffy after installing.

Once the CLI is installed, sign in with your subscription and select **Check and enable**
for each provider. **Make default** selects the provider for new chats and AI
actions. Existing conversations keep their provider. Disconnecting leaves the
CLI signed in. If the default is disconnected, the remaining provider becomes
the default. Diffy stores the connection choices, default provider and
per-provider model selections in the OS credential store. The portable file also carries the default provider and model names.
Choose the CLI default or a visible model from the local Codex catalog or a specific version reported by Claude Code or Grok Build. Legacy credentials under
Diffy.AI / providers remain unused and can be removed manually.

- **Generate description** uses the title and current notes for an issue, or the
  title and filtered comparison patches for a PR. The result replaces the
  editable description. Creating the issue or PR remains a separate action.
- **Show summary** opens a right-hand drawer in PR details and Review.
  It uses the title, filtered
  description, linked issue numbers, change statistics, CI status and filtered
  diff excerpts. Select a suggested file to open its diff. Summaries can be
  reused for 24 hours from the local unencrypted GitHub cache per credential,
  repository, PR and head commit. Use the refresh icon to regenerate.
- **Open in chat** prepares an editable diagnostic question with filtered log excerpts
  for a failed Actions job or up to three failed jobs in a PR pipeline.
  The PR is attached when you start from its pipeline. Review the excerpts
  for sensitive information before sending.
- **Analyze failure** opens a right-hand drawer. In Actions it uses an excerpt from the selected failed job.
  Diffy looks among the workflow's 50 latest successes for an earlier run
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
Switching does not send anything until you submit a message. Diffy checks the
connected providers on startup, after chats finish and every five minutes. Refreshing
limits queries the signed-in CLI without sending a model prompt. Older CLIs
or unsupported plans may omit these values.

These actions send context via stdin to the selected CLI. Patch excerpts are
limited to 6,000 characters per file and 24,000 total. Log excerpts are limited
to 6,500 characters per job. Filters can miss secrets. Check your inputs first.
The CLI contacts its provider using your account. Plan limits and any
additional usage billing enabled on your account apply.

## Updates and system tray

Open **Settings → Appearance** to keep Diffy in the system tray or macOS
menu bar when closing the window. This setting defaults to off. Use the
icon menu to open, refresh or quit. Finish active chats and review submissions
before quitting from the menu.

On unpackaged Windows x64 and Apple silicon macOS, Diffy checks the
public GitHub Releases API at startup and every 24 hours by default.
Turn off automatic checks or select **Check for updates** in Appearance.
**Quit and install** downloads the installer, checks its size and SHA-256
against GitHub's release metadata and opens it after saving your work.
Existing Windows setup installations upgrade silently after confirmation.
Portable copies launch the setup wizard and remain in place. On macOS,
complete the package installer. Published installers require Authenticode on Windows and Developer ID signing and notarization on macOS. MSIX installations use their distribution channel.

### Publishing a desktop release

Set the version in `desktop/Cargo.toml`, refresh `desktop/Cargo.lock` and
push a matching stable tag such as `v0.1.0` on the intended commit. The
Desktop workflow checks the tag against the package version and builds both
platforms. Only a tag push publishes the installers, portable ZIPs and
`SHA256SUMS.txt` to GitHub Releases. Branch and manual builds produce
development artifacts. CI signs Windows executables with temporary test
certificates and applies an ad hoc signature to the macOS app. The preview
PKG and MSIX are unsigned. CI installs and verifies the macOS package and
tests Windows setup, upgrade, settings retention and uninstall.

Tag builds fail before publication unless both platforms pass signing and
verification. Set these GitHub Actions secrets in the release repository.

- `WINDOWS_PFX_BASE64` and `WINDOWS_PFX_PASSWORD` for an exportable,
  trusted Authenticode signing identity with its private key.
- `MAC_CERTIFICATES_P12` (base64) and `MAC_CERTIFICATES_PASSWORD` for a
  PKCS#12 containing both Developer ID Application and Developer ID
  Installer identities with private keys.
- `APPLE_TEAM_ID`, `APPLE_ID` and `APPLE_APP_PASSWORD` (app-specific)
  for notarization of the app and package.

## Desktop for macOS and Windows

Diffy uses Rust and [GPUI](https://github.com/zed-industries/gpui) for the entire desktop interface. The binary embeds Geist and Geist Mono. Include both font licenses from `desktop/src/native` when redistributing it.

Windows [MSIX packages](../desktop/windows/README.md) include GitHub CLI and a
Start menu entry. The **Desktop** workflow produces unsigned development
artifacts. A Store submission requires Partner Center identity values and
Microsoft certification before users can install the Store-signed package.

For Windows, extract the portable Diffy-Windows.zip with its tools folder and
licenses intact and run diffy.exe. For GitHub features on macOS and local
source builds, install [GitHub CLI](https://cli.github.com/) separately.
You can also [use chat without GitHub](#chat-without-a-github-account).
For the dashboard, launch Diffy and select
**Sign in with GitHub** if prompted. Enter the displayed code at
[github.com/login/device](https://github.com/login/device). Diffy uses
the CLI's active github.com account at startup. To switch accounts, use
`gh auth switch` and restart Diffy. **Sign out** in the profile disconnects Diffy and removes its dashboard snapshot. Diffy stays disconnected across restarts until you reconnect. The shared GitHub CLI login and the separate REST and avatar caches are retained. No web OAuth app, web sessions or
personal token in a project .env file are needed. Rust keeps the token outside the UI. The local Diffy cache directory contains github.sqlite3 with unencrypted GitHub responses, potentially including private content. Entries are scoped by credential. REST responses are revalidated using ETags. Diffy opens with your last dashboard, up to seven days old, and shows its time until fresh data arrives. Notes, tabs and local chats work offline. It checks for changes every minute and reloads everything at least every five minutes. If GitHub's request limit is reached, Diffy shows when it continues. Avatar images are reused for up to 24 hours. These reuse limits do not erase stored data. Cache cleanup removes entries older than seven days on startup. The body budget is 64 MiB with a 2 MiB limit per entry.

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

The Windows executable is `desktop/target/release/diffy.exe`. Diffy is native only; there is no web interface.


Set `DIFFY_TIMINGS=1` when running from a terminal to log authentication, validated preview (when available), and overview fetch durations to stderr. These durations exclude rendering. On Windows use a debug build for console output.

### Measuring desktop performance

Run the following commands from `desktop/` on Windows or macOS with the Rust toolchain installed.

```sh
cargo test --release --locked frames::measure_core -- --ignored --exact --nocapture --test-threads=1
cargo test --release --locked frames::measure_frames -- --ignored --exact --nocapture --test-threads=1
```

The first command measures local search, PR context preparation and pagination with synthetic data. It requires no GitHub account. The second opens a hidden window and measures draw times after warm-up. Set `DIFFY_BENCH=dropdown,chat,diff` to select specific window cases. A 60 Hz display has about 16.7 ms per frame, including work outside the drawing measurement.

The Desktop workflow reports median and 95th percentile times in microseconds. Compare the same workload and runner across several runs. The Windows window test is optional because some runners lack a usable graphics session. A missing window result means that the run did not measure that case.

For an interactive check, open a repository list with more than 100 entries and scroll past the first page with the arrow keys. Check that the selected row stays visible and Enter selects the right entry. Repeat after changing accounts. To check idle CPU and memory, let a release build settle with no running agents and compare the same dashboard in the foreground and background for one minute each.
