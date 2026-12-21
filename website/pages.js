import {
    RefreshCw,
    GitBranch,
    Folder,
    FileText,
    GitCommitHorizontal,
    ArrowUp,
    Plus,
    ChevronDown,
    Check,
    Play,
    Square,
    Search,
    MessageSquare,
    ArrowUpRight,
    Settings,
    House,
    Bell,
    Sparkles,
    Palette,
    Book,
    Shield,
    PenLine,
    Box,
    Database,
} from "lucide"
import { icon, act, escapeText as esc } from "./ui"
import { symbol, usagePanel } from "./rail"
import { pip } from "./pip"
import { chart, team } from "./agents"
import "./pages.css"

export const threads = {
    agent: [
        "Build project settings",
        "Build #241. Split the navigation, permissions and tests across three agents.",
        "I started three tasks in separate worktrees. Open a row to inspect the changes.",
    ],
    metrics: ["Compare build times", "Compare our last four build times.", "Cached builds took five seconds on Thursday. Where should we look next?"],
    analysis: [
        "Review keyboard shortcuts",
        "Review #248 before I merge.",
        "The shortcut works on macOS and Windows. Add a test for a focused text input so the command menu never interrupts typing.",
    ],
}
const code = {
    248: [
        "commands.ts",
        "openMenu()",
        'bind("⌘ K", openMenu)',
        "Command menu",
        "Use Ctrl K on Windows and ⌘ K on macOS. Ignore shortcuts while a form field has focus.",
    ],
    193: [
        "session.ts",
        "return session",
        "return refresh(session)",
        "Refresh expired sessions",
        "Wait for the refresh request before repeating the original call. A failed refresh returns the user to sign-in.",
    ],
    187: [
        "permissions.ts",
        "return roles",
        "return cache.set(user.id, roles)",
        "Permission cache",
        "Invalidate cached permissions when a member changes roles. The integration test still returns the previous permissions.",
    ],
    252: [
        "settings.tsx",
        "<Team />",
        "<Members />\n+   <Permissions />",
        "Separate settings routes",
        "Members and Permissions now have independent URLs. Existing team links redirect to Members.",
    ],
}
const issueText = {
    241: [
        "Each settings page needs a bookmarkable URL.",
        "Split Members and Permissions",
        "Preserve links to the old settings page",
        "Check keyboard navigation",
    ],
    236: ["Make workspace colors easier to distinguish.", "Add an accent picker", "Save the preference locally", "Check contrast in both themes"],
    182: [
        "Let maintainers invite teammates without leaving the dashboard.",
        "Validate the email address",
        "Choose an initial role",
        "Expire unused invitations after a week",
    ],
}
const refresh = () => act("refresh", icon(RefreshCw), "", "Refresh")
export function choices(action, names, current) {
    return `<div class="subnav">${names.map((n) => act(action + ":" + n, n, current === n ? "chosen" : "")).join("")}</div>`
}
function heading(name, actions = "") {
    return `<div class="page-head"><b>${name}</b>${actions}</div>`
}
function fold(name, body, open = false, meta = "") {
    return `<details class="native-fold" ${open ? "open" : ""}><summary>${name}<small>${meta}</small>${symbol("right")}</summary><div>${body}</div></details>`
}
function top(repo, r) {
    const pr = r?.[4]
    return `<div class="tab-head">${symbol(r ? (pr ? "pr" : "issue") : "repo")}${r ? act("open:" + repo, "orbit/" + repo) + symbol("right") + (pr ? "Pull request" : "Issue") + " #" + r[0] : "Repository"}<span></span>${act("ask:" + (r ? r[0] : repo), "Ask AI", "mini")}${refresh()}${act("copy:" + (r ? r[0] : repo), icon(ArrowUpRight), "", "View GitHub link")}</div><h2>${r ? esc(r[1]) : "orbit/" + repo}</h2>`
}
function linkRow(r) {
    return act(
        "open:" + r[0],
        `${symbol(r[4] ? "pr" : "issue")}<small>#${r[0]}</small><span>${esc(r[1])}<small>orbit/${r[3]} · sam · 12m ago</small></span><i class="ci ${r[4]}"></i>${symbol("right")}`,
        "entry"
    )
}
export function repository(repo, items) {
    const rows = items.filter((r) => r[3] === repo)
    const commits = rows
        .filter((r) => r[4])
        .map((r, i) =>
            act(
                "open:" + r[0],
                icon(GitCommitHorizontal) + `<span>${r[1]}<small>sam · ${i + 1}h ago</small></span><code>${["9a7ce42", "39f21aa"][i]}</code>`,
                "entry"
            )
        )
        .join("")
    const files = rows
        .filter((r) => r[4])
        .map((r) => act("file:" + r[0], icon(FileText) + code[r[0]][0], "entry"))
        .join("")
    return `<div class="tab-body">${top(repo)}<p>${repo === "web" ? "Orbit workspace, project settings and navigation." : "Authentication, sessions and permission checks for Orbit."}</p>
 <div class="facts"><span>private</span>TypeScript ${icon(GitBranch)} main <small>128 stars · 16 forks</small></div>
 ${fold("Commit history", commits, false, "Last commit 12m ago")}
 ${fold("Files", fold(icon(Folder) + " src", files, true) + act("readme:" + repo, icon(FileText) + " README.md", "entry"), true, "main")}
 ${[true, false]
     .map((pr) => {
         const list = rows.filter((r) => !!r[4] === pr)
         return fold((pr ? "Open pull requests" : "Open issues") + " <b>" + list.length + "</b>", list.map(linkRow).join(""), true)
     })
     .join("")}</div>`
}
export function itemPage(r, item, detail) {
    const [id, , state, repo, ci] = r,
        linked = id === 241 ? item("252") : id === 252 ? item("241") : null
    return `<div class="tab-body">${top(repo, r)}<div class="facts"><span class="open">Open</span> sam opened 2h ago ${ci ? `<code>${icon(GitBranch)} feature/${id} → main</code><ins>+32</ins><del>−9</del> Reviews <i class="avatar">A</i>` : 'Assignee <i class="avatar">A</i> alex'}${act("status:" + id, state, "badge " + state)}<span>High</span></div>
 ${linked ? fold(ci ? "Linked issues" : "Linked pull requests", linkRow(linked), true, "1") : ""}
 <div class="tab-detail">${detail(r, String(id))}</div></div>`
}
export function diff(id) {
    const [name, old, next] = code[id]
    return `<div class="source"><b>${icon(FileText)} src/${name}</b><pre>@@ -18,3 +18,4 @@
  ${id == 252 ? "&lt;SettingsLayout&gt;" : "export function setup() {"}
<del>−   ${esc(old)}</del><ins>+   ${esc(next)}</ins>  ${id == 252 ? "&lt;/SettingsLayout&gt;" : "}"}</pre></div>`
}
export function description(r, done) {
    const [id, , , , ci, body] = r
    const info = ci ? code[id] : issueText[id]
    if (!info) return `<p>${esc(body)}</p>`
    return `<h4>${ci ? info[3] : "Summary"}</h4><p>${esc(body)}</p><p>${ci ? info[4] : info[0]}</p><h4>${ci ? "Test plan" : "Acceptance criteria"}</h4>
 ${(ci ? ["Run unit and integration tests", "Verify the change in a local preview"] : info.slice(1)).map((task, i) => `<label class="todo"><input type="checkbox" data-task="${id}-${i}" ${(done[id + "-" + i] ?? (i === 0 && ci !== "fail")) ? "checked" : ""}>${task}</label>`).join("")}`
}
export function review(r, draft, decision, done) {
    const id = r[0]
    return `<div class="review-page">${heading("Review #" + id, act("open:" + id, "View pull request", "mini"))}<p>${r[1]}</p>
 <div class="review-layout"><div><b>Files changed</b><label class="todo"><input type="checkbox" data-task="file-${id}" ${done["file-" + id] ? "checked" : ""}>${code[id][0]}</label></div>${diff(id)}</div>
 <h4>Finish review</h4>${choices("decision:" + id, ["Comment", "Approve", "Request changes"], decision)}
 <textarea data-draft="review${id}" placeholder="Leave a review" aria-label="Review draft">${esc(draft || "")}</textarea>
 ${act("approve:" + id, "Submit review", "primary")}</div>`
}
export function pipeline(r) {
    const failed = r[4] === "fail",
        running = r[4] === "pending"
    return `<div class="jobs">${heading("CI · #" + r[0], act("runChat:" + r[0], "Open in chat", "mini") + (r[4] !== "pass" ? act("rerun:" + r[0], "Re-run jobs", "mini") : ""))}
 ${["Lint", "Unit tests", "Build"]
     .map((name, i) => {
         const state = i === 0 ? "pass" : i === 2 && failed ? "pending" : r[4]
         return fold(
             `<i class="ci ${state}"></i>${name}`,
             `<pre>${state === "fail" ? "FAIL permissions.spec.ts\nExpected viewer, received admin\n1 failed · 47 passed" : state === "pending" ? "Waiting for the previous step…" : i === 1 ? "48 passed · 0 failed" : "Process completed with exit code 0."}</pre>`,
             state === "fail",
             state === "pending" ? "Waiting" : ["14s", "42s", "1m 12s"][i]
         )
     })
     .join("")}</div>`
}
export function actions(items, current) {
    const rows = items.filter((r) => r[4])
    const statuses = { All: "", Running: "pending", Failed: "fail", Successful: "pass", Waiting: "wait" }
    const filtered = rows.filter((r) => current === "All" || r[4] === statuses[current])
    const nav = Object.entries(statuses)
        .map(([name, value]) =>
            act("runs:" + name, `${name}<b>${rows.filter((r) => !value || r[4] === value).length}</b>`, current === name ? "chosen" : "")
        )
        .join("")
    return (
        heading("Workflow runs", refresh() + act("runMenu", "•••", "", "Workflow options")) +
        `<div class="subnav">${nav}</div>` +
        ["Running", "Today"]
            .map((group) => {
                const set = filtered.filter((r) => (r[4] === "pending") === (group === "Running"))
                return set.length
                    ? `<h4>${group} · ${set.length}</h4><div class="runs">${set.map((r) => fold(`<i class="ci ${r[4]}"></i><span>${r[1]}<small>orbit/${r[3]} · CI · Pull Request #${r[0]}</small></span>`, pipeline(r), false, r[4] === "pending" ? "Running" : "12m ago")).join("")}</div>`
                    : ""
            })
            .join("") +
        (filtered.length ? "" : "<p>No workflow runs match this filter.</p>")
    )
}
export function docker(services, current) {
    const running = Object.values(services).filter(Boolean).length
    const rows = Object.entries(services)
        .map(([name, on], i) => {
            const img = ["orbit/web:latest", "postgres:16", "redis:7"][i],
                port = [3000, 5432, 6379][i]
            if (current === "Images")
                return fold(icon(Box) + img, `<p>Used by ${name} · linux/amd64 · Built yesterday</p>`, false, ["184 MB", "412 MB", "117 MB"][i])
            if (current === "Volumes")
                return i
                    ? fold(
                          icon(Database) + "orbit_" + name.split("-")[0],
                          `<p>Local volume · Attached to ${name}</p>`,
                          false,
                          i === 1 ? "1.2 GB" : "16 MB"
                      )
                    : ""
            return `<div class="service"><div>${act("inspect:" + name, `<i class="ci ${on ? "pass" : "pending"}"></i><span>${name}<small>${img} · ${on ? "Up 2 hours" : "Exited"}</small></span>`)}<small>${on ? "0.2% CPU · " + [96, 172, 8][i] + " MB" : "Stopped"}</small>${act("service:" + name, icon(on ? Square : Play), "", on ? "Stop" : "Start")}</div><small>localhost:${port}</small></div>`
        })
        .join("")
    return (
        heading("Docker", refresh()) +
        choices("docker", ["Containers", "Images", "Volumes"], current) +
        (current === "Containers"
            ? heading("All containers", act("power:start", "Start all", "mini") + act("power:stop", "Stop all", "mini")) +
              fold("orbit", rows, true, running + " / 3 running")
            : `<div class="runs">${rows}</div>`)
    )
}
export function notesList(notes, label, sort, view) {
    const ids = Object.keys(notes)
    if (sort === "A–Z") ids.sort((a, b) => label(a).localeCompare(label(b)))
    else ids.reverse()
    const list = (keys) =>
        `<div class="note-list ${view}">${keys.map((id) => act("open:" + id, `${symbol("note")}<span>${esc(label(id))}<small>${esc(notes[id].slice(0, 100) || "Empty note")}</small></span>`, "entry")).join("")}</div>`
    return (
        heading("Notes", act("import", "Import .md", "mini") + act("note", "+ New note", "primary")) +
        `<div class="note-controls"><input type="search" aria-label="Search notes" placeholder="Search notes" data-notes>${choices("sort", ["Recent", "A–Z"], sort)}${choices("view", ["List", "Cards"], view)}</div>
 <h4>Pinned</h4>${list(["note"])}<h4>${sort === "Recent" ? "Recent notes" : "Notes A–Z"}</h4>${list(ids.filter((id) => id !== "note"))}<p class="no-notes" hidden>No matching notes</p>`
    )
}
const days = Array.from({ length: 364 }, (_, i) => Math.round(Math.abs(Math.cos(i * 13.4) * Math.sin(i * 2.7)) * 12) * (i % 7 === 6 ? 0 : 1))
function activity(kind) {
    const weeks = Array.from({ length: 52 }, (_, i) => days.slice(i * 7, i * 7 + 7).reduce((a, b) => a + b, 0))
    const months = "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split(" ")
    const weekdays = "Mon Tue Wed Thu Fri Sat Sun".split(" ")
    const sum = (values) => values.reduce((a, b) => a + b, 0)
    const streaks = days.reduce(
        (a, n) => {
            if (n) a[a.length - 1]++
            else a.push(0)
            return a
        },
        [0]
    )
    const bins =
        kind === "Weekdays"
            ? weekdays.map((d, i) => sum(days.filter((_, n) => n % 7 === i)))
            : kind === "Months"
              ? months.map((m, i) => sum(days.filter((_, n) => Math.floor((n * 12) / 364) === i)))
              : weeks
    const labels = kind === "Weekdays" ? weekdays : kind === "Months" ? months : weeks.map((_, i) => (i % 8 ? "" : "W" + (i + 1)))
    const chart =
        kind === "Heatmap"
            ? '<div class="calendar-labels">' +
              months.map((m) => "<span>" + m + "</span>").join("") +
              '</div><div class="activity">' +
              days
                  .map(
                      (count, i) =>
                          '<i title="Week ' +
                          (1 + Math.floor(i / 7)) +
                          " · " +
                          weekdays[i % 7] +
                          " · " +
                          count +
                          ' commits" style="opacity:' +
                          (count ? 0.24 + (0.76 * count) / 12 : 0.09) +
                          '"></i>'
                  )
                  .join("") +
              "</div><small>Hover a day for commits</small>"
            : '<div class="plot">' +
              bins
                  .map(
                      (n, i) =>
                          '<div title="' +
                          n +
                          ' commits"><i style="height:' +
                          (100 * n) / Math.max(...bins) +
                          '%"></i><small>' +
                          labels[i] +
                          "</small></div>"
                  )
                  .join("") +
              "</div>"
    return (
        '<section class="statistics">' +
        heading("Activity", refresh() + choices("chart", ["Heatmap", "Weekdays", "Weekly trend", "Months"], kind)) +
        "<b>" +
        sum(days) +
        " commits</b> · " +
        days.filter(Boolean).length +
        " active days" +
        chart +
        '<div class="streak">Current streak <b>' +
        streaks.at(-1) +
        "d</b> Longest streak <b>" +
        Math.max(...streaks) +
        "d</b></div></section>"
    )
}
export function profile(kind) {
    return `<div class="identity"><i class="avatar">A</i><div><b>Alex Morgan</b><small>@alex</small></div>${act("help", "Help", "mini")}${act("signout", "Sign out", "mini")}</div>
 ${activity(kind)}
 ${heading("Repositories", "<small>Recently pushed</small>")}
 ${fold("My repositories", ["web", "api"].map((repo, i) => act("open:" + repo, symbol("repo") + `<span>orbit/${repo}<small>TypeScript · ${i ? "1h" : "12m"} ago</small></span>Private ${symbol("right")}`, "entry")).join(""), true, "2")}`
}

export function inbox(items, unread) {
    const recent = [items.find((r) => r[0] === 248), items.find((r) => r[0] === 187)]
    return (
        heading("Notifications" + ` <small>${unread} unread</small>`, unread ? act("read", "Mark all read") : "") +
        (recent
            .slice(0, unread)
            .map((r) =>
                act(
                    "open:" + r[0],
                    symbol(r[4] ? "pr" : "issue") +
                        `<span>${esc(r[1])}<small>orbit/${r[3]} · ${r[4] === "fail" ? "My pipeline failed" : r[4] ? "Review requested" : "Assigned"} · 12m ago</small></span>`,
                    "entry"
                )
            )
            .join("") || "<p>All caught up</p>")
    )
}
function themeCards(selected) {
    const sample = (light) => '<span class="theme-sample ' + (light ? "light" : "") + '"><i></i><i></i><i></i><i></i></span>'
    return (
        '<div class="themes">' +
        ["System", "Dark", "White"]
            .map((name) =>
                act(
                    "theme:" + name,
                    "<span>" + (name !== "White" ? sample(false) : "") + (name !== "Dark" ? sample(true) : "") + "</span>" + name,
                    selected === name ? "selected" : ""
                )
            )
            .join("") +
        "</div>"
    )
}
export function settings(name, provider, win, options) {
    const links = ["Appearance", "Dashboard", "Notifications", "Repositories", "AI"]
    const controls = links
        .map((v, i) => act("settings:" + v, icon([Palette, House, Bell, Book, Sparkles][i]) + v, v === name ? "chosen" : ""))
        .join("")
    const toggle = (label) =>
        `<label class="option">${label}<input type="checkbox" data-option="${label}" ${options[label] !== false ? "checked" : ""}></label>`
    const body = {
        Appearance:
            () => `<h4>Theme</h4>${themeCards(win.dataset.theme || "Dark")}<h4>Accent color</h4><div class="swatches">${["Green", "Blue", "Violet", "Orange", "Yellow", "Pink"].map((c, i) => act("color:" + c, `<span style="background:${["#238636", "#1b62c5", "#7446c3", "#bc6129", "#bd9124", "#b33575"][i]}">${c === (win.dataset.color || "Green") ? icon(Check) : ""}</span>${c}`, "", c)).join("")}</div>
 <h4>Images</h4>${["Load GitHub images", "Load external images", "Play animated GIFs"].map(toggle).join("")}<h4>Keyboard shortcuts</h4>${act("search", icon(Search) + " Search and commands · Ctrl K", "mini")}`,
        Dashboard: () => ["Review requested", "Group dependency updates", "Show linked pull requests"].map(toggle).join(""),
        Notifications: () =>
            ["Review requested alerts", "My pipeline failed", "Pull request approved", "Ready to merge", "New comment", "Mentions"]
                .map(toggle)
                .join(""),
        Repositories: () => ["orbit/web", "orbit/api"].map(toggle).join(""),
        AI: () =>
            `<div class="subscription">${act("usage:Codex", "ChatGPT · Codex", provider === "Codex" ? "primary" : "mini")}${act("usage:Claude", "Claude Code", provider === "Claude" ? "primary" : "mini")}${heading("Subscription usage", refresh())}${usagePanel(provider)}</div>`,
    }
    return `<div class="drawer-head">${icon(Settings)} Settings ${act("dismiss", symbol("close"), "", "Close settings")}</div><div class="drawer-body"><div>${controls}</div><div>${name === "Appearance" ? "" : "<h3>" + name + "</h3>"}${body[name]()}</div></div>`
}
export const efforts = {
    Codex: ["Auto", "Low", "Medium", "High", "Extra high", "Max", "Ultra", "Persistent"],
    "Claude Code": ["Auto", "Low", "Medium", "High", "Max"],
}

export function modelMenu({ model, effort }) {
    const levels = efforts[model]
    const n = effort[model]
    return `<div class="model-menu">
        ${Object.keys(efforts)
            .map((name) => act("selectModel:" + name, name + (name === model ? icon(Check) : ""), "entry"))
            .join("")}
        <label>Reasoning effort <output>${levels[n]}</output></label>
        <div class="effort" style="--level:${n / (levels.length - 1)}">
            <div>${levels.map((level) => `<i title="${level}"></i>`).join("")}</div>
            <input type="range" aria-label="Reasoning effort" aria-valuetext="${levels[n]}" min="0" max="${levels.length - 1}" step="1" value="${n}" data-effort>
        </div>
        <small>Auto<span>${levels.at(-1)}</span></small>
    </div>`
}
export function chatPage(id, state) {
    const welcome = id === "Chat"
    const reply = (text, kind) =>
        `<div class="reply">${pip(kind === "agent" ? "build" : "idle")}<div>${esc(text)}${kind === "metrics" ? chart() : kind === "agent" ? team() : ""}${kind === "analysis" ? act("open:248", symbol("pr") + " #248 Keyboard shortcuts", "entry") : ""}</div></div>`
    const { mode, model, project, folder, prompt, context, full, effort } = state
    const dropdown = (action, text) => act(action, text + icon(ChevronDown))
    const workspace = project
        ? dropdown("project", icon(GitBranch) + project.split("/").pop())
        : (folder ? "" : dropdown("project", icon(GitBranch) + "Repo")) + dropdown("folder", icon(Folder) + (folder || "Folder"))
    const source = (kind, title) => {
        const count = context.filter((c) => c.kind === kind).length
        return dropdown("sources:" + kind, symbol(kind) + title + (count ? " (" + count + ")" : ""))
    }
    const access = mode === "Agent" ? icon(Shield) + "Agent · " + (full ? "Full access" : "Ask first") : mode
    const examples = ["Explore", "Build", "Review"].map((v, i) => act("prompt:" + v, icon([MessageSquare, PenLine, Shield][i]) + v, "mini")).join("")
    const recent = Object.entries(threads)
        .map(([key, [name]], i) =>
            act(
                "open:" + key,
                symbol("discussion") + `<span>${esc(name)}</span><small>${i === 0 ? "Agent · 2m" : "Ask · " + i * 15 + "m"}</small>`,
                "entry"
            )
        )
        .join("")
    const body = welcome
        ? `<div class="welcome">${pip()}<h2>What are we building?</h2><div>${examples}</div></div><h4>Recent chats · ${Object.keys(threads).length}</h4><div class="runs">${recent}</div>`
        : `<div class="bubble">${esc(threads[id][1])}</div>${reply(threads[id][2], threads[id][3] || id)}${(state.log[id] || []).map(([q, a, type]) => `<div class="bubble">${esc(q)}</div>${reply(a, type)}`).join("")}`
    return `<div class="chat"><div class="page-head">${symbol("discussion")}<b>${welcome ? "Chat" : esc(threads[id][0])}</b>${welcome ? "" : act("page:Chat", icon(Plus), "", "New chat")}</div>
 <div class="chat-scroll">${body}</div>
 <div class="chat-dock">
 <div class="chat-context">${workspace}${source("pr", "PR")}${source("issue", "Issue")}${dropdown("mode", access)}</div>
 <form data-form="chat" class="composer">${context.map(({ name }, i) => act("detach:" + i, esc(name) + " ×", "mini")).join("")}<input required maxlength="500" aria-label="Message" value="${esc(prompt)}" placeholder="${mode === "Agent" ? "Describe a task…" : "Ask a question…"}">
 <div>${act("attach", icon(Plus), "", "Attach files or images")}${dropdown("model", model + `<small data-current-effort>${efforts[model][effort[model]]}</small>`)}<button type="submit" class="primary" aria-label="Send message">${icon(ArrowUp)}</button></div></form></div></div>`
}
