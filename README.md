# gitboard

A lean dashboard for your work on GitHub: assigned issues and pull requests, review requests and pipelines at a glance, with live status instead of constant reloading.

## Features

**Todos** (`/github`)
- Assigned issues and PRs, grouped by repository; PRs appear under the issue they close
- A separate "review requested" section; Dependabot PRs are grouped as "Dependency Updates"
- Live status via GitHub polling: CI, merge conflicts, reviews and comments
- Details right in the row: description, comments, changes (diff with syntax highlighting), pipeline with job logs
- Actions: merge, close and reopen (with undo), reviews, comments
- Edit project status and sprint (GitHub Projects) and "blocked by" inline
- Create issues, including several in a row
- After a push: a prompt with a dialog to open the pull request
- Notifications, rate-limit display, keyboard shortcuts

**Actions** (`/actions`)
- Your latest workflow runs across all repositories

The interface is in German.

## Desktop for macOS and Windows

Gitboard runs only in the [GPUI](https://github.com/zed-industries/gpui)
desktop window. Wry embeds WebView2 on Windows and WKWebView
on macOS. Vite builds static React assets. Rust serves them directly to the webview and handles GitHub API calls over IPC. The app needs no listening port or Node runtime.

Windows [MSIX packages](desktop/windows/README.md) include GitHub CLI and a
Start menu entry. The **Desktop** workflow produces unsigned development
artifacts. A Store submission requires Partner Center identity values and
Microsoft certification before users can install the Store-signed package.

For Windows, extract the portable Gitboard-Windows.zip with its ui and
tools folders intact and run gitboard.exe. For macOS and local source builds,
install [GitHub CLI](https://cli.github.com/) separately. Launch Gitboard and select
**Mit GitHub anmelden** if prompted. Enter the displayed code at
[github.com/login/device](https://github.com/login/device). Gitboard uses
the CLI's active github.com account at startup. To switch accounts, use
`gh auth switch` and restart Gitboard. No web OAuth app, web sessions or
personal token in a project .env file are needed. Rust keeps the token outside the UI. The local Gitboard cache directory contains github.sqlite3 with unencrypted GitHub responses, potentially including private content. Entries are scoped by credential and revalidated using ETags. The body budget is 64 MiB with a 2 MiB limit per entry.

To build locally, install Node.js 24, stable Rust and the native build tools (Xcode on
macOS or Visual Studio's Desktop development with C++ workload and Windows SDK
on Windows), then run:

```sh
npm ci
npm run build
npm test
cargo test --manifest-path desktop/Cargo.toml --locked
npm start
```

## Stack

Rust · Vite · React 19 · [Base UI](https://base-ui.com) · CSS Modules · [Shiki](https://shiki.style). GitHub is accessed via GraphQL and REST. REST requests for unchanged data are answered via ETag and cost no rate limit.
