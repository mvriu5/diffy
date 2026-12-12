# gitboard

A lean dashboard for your work on GitHub: assigned issues and pull requests, review requests and pipelines at a glance, with live status instead of constant reloading.

## Features

**Todos** (`/github`)
- Assigned issues and PRs, grouped by repository; PRs appear under the issue they close
- A separate "review requested" section; Dependabot PRs are grouped as "Dependency Updates"
- Live status via Server-Sent Events: CI, merge conflicts, reviews and comments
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

The [GPUI](https://github.com/zed-industries/gpui) window in [`desktop/`](desktop/)
hosts the same dashboard components, CSS, fonts, shortcuts, live updates and
server actions as the web app. Wry embeds WebView2 on Windows and WKWebView
on macOS. A bundled Node runtime starts Next.js on a random loopback port
with a private window key and exits when the window closes. No separate
server, Node installation or browser tab is needed to run the packaged app.

Windows [MSIX packages](desktop/windows/README.md) include GitHub CLI and a
Start menu entry. The **Desktop** workflow produces unsigned development
artifacts. A Store submission requires Partner Center identity values and
Microsoft certification before users can install the Store-signed package.

For Windows, extract the portable Gitboard-Windows.zip with its runtime and
tools folders intact and run gitboard.exe. For macOS and local source builds,
install [GitHub CLI](https://cli.github.com/) separately. Launch Gitboard and select
**Mit GitHub anmelden** if prompted. Enter the displayed code at
[github.com/login/device](https://github.com/login/device). Gitboard uses
the CLI's active github.com account and does not read the web app's .env files.

To build locally, install Node.js 24, stable Rust and the native build tools (Xcode on
macOS or Visual Studio's Desktop development with C++ workload and Windows SDK
on Windows), then run:

```sh
npm ci
node desktop/build-ui.mjs
node desktop/test-ui.mjs
cd desktop
cargo test --locked
cargo run --release --locked
```

## Stack

[Next.js 16](https://nextjs.org) (App Router, Cache Components) · React 19 · [Base UI](https://base-ui.com) · CSS Modules · [Shiki](https://shiki.style). GitHub is accessed via GraphQL and REST. REST requests for unchanged data are answered via ETag and cost no rate limit.

## Run locally

Requires Node.js 20 or newer.

```bash
npm install
cp .env.example .env.local
npm run dev
```

Then open <http://localhost:3000>.

For local development, a personal token in `.env.local` is enough: a [classic personal access token](https://github.com/settings/tokens) with the scopes `repo`, `read:org`, `project` and `notifications`.

```env
GITHUB_TOKEN=ghp_…
```

Without an OAuth app configured, `next dev` uses this token for all requests. In production it is never used.

## Set up sign-in (for multiple users)

Each user signs in with their own GitHub account. Every request runs with their token, so everyone sees and changes only what GitHub allows them to.

1. **Create an OAuth app** under [GitHub → Settings → Developer settings → OAuth Apps](https://github.com/settings/developers):
   - Homepage URL: `https://<your-domain>`
   - Authorization callback URL: `https://<your-domain>/auth/callback` (locally `http://localhost:3000/auth/callback`)
2. **Generate a client secret** and set it together with the client ID:

   ```env
   GITHUB_CLIENT_ID=…
   GITHUB_CLIENT_SECRET=…
   SESSION_SECRET=…   # at least 32 characters
   ```

   Generate a `SESSION_SECRET` with:

   ```bash
   node -e "console.log(require('crypto').randomBytes(32).toString('base64url'))"
   ```

3. **Approve it in organizations:** if an organization restricts third-party OAuth app access, an admin has to approve the app once. Otherwise its repositories are missing.

A GitHub App works too; its tokens expire and are renewed automatically. However, GitHub gives these tokens no access to notifications, and the app has to be installed in every organization. That is why the OAuth app is the recommended option.

### Environment variables

| Variable | Required | Description |
| --- | --- | --- |
| `GITHUB_CLIENT_ID` | yes | Client ID of the OAuth app |
| `GITHUB_CLIENT_SECRET` | yes | Client secret of the OAuth app |
| `SESSION_SECRET` | yes | Key for the session cookies, ≥ 32 characters; changing it signs everyone out |
| `APP_URL` | behind a proxy | Public address, e.g. `https://gitboard.example.com` |
| `ALLOWED_ORIGINS` | behind a proxy | Additional allowed hosts for Server Actions (comma-separated) |
| `ALLOWED_LOGINS` | no | Only these GitHub logins may sign in (comma-separated) |
| `GITHUB_OAUTH_SCOPES` | no | Default: `repo read:org project notifications` |
| `GITHUB_TOKEN` | no | Only for `next dev` without an OAuth app |
| `GITHUB_WEB_URL`, `GITHUB_GRAPHQL_URL`, `GITHUB_REST_URL` | no | For GitHub Enterprise |

## Hosting

```bash
npm run build
npm start
```

- **A long-running Node server**, e.g. Docker on a VPS, Railway or Fly.io. Serverless platforms don't fit: the live stream, background polling and caches need a process that keeps running.
- **Exactly one instance:** caches and pollers live in memory.
- **HTTPS is required:** in production the cookies are `Secure` and HSTS is on.

## Security

- **Sign-in** via GitHub OAuth with `state` (against CSRF) and PKCE. After sign-in, users are only sent back to paths on this site.
- **Session** in a cookie with `httpOnly`, `Secure` and `SameSite=Lax`, encrypted with AES-256-GCM. The browser holds only ciphertext. Signing in again is required after 30 days.
- **Signing out** revokes the token at GitHub and clears the site's data in the browser.
- **Sign-in required:** the proxy (`src/proxy.ts`) checks every request, and every GitHub request checks the session itself as well.
- **No shared data:** caches, ETags, pollers and notifications are kept separate per user.
- **Security headers:** CSP, HSTS, `X-Frame-Options: DENY`, `nosniff` and `Referrer-Policy`.

## Scripts

| Command | |
| --- | --- |
| `npm run dev` | Development server |
| `npm run build` | Production build |
| `npm start` | Production server |
| `npm run lint` | ESLint |
