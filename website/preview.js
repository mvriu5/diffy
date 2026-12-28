import { mountChatRail } from "./chat-rail"
import * as views from "./pages"
import { setAppearance } from "./appearance"
import { updateAnswer } from "./agents"
import { icon, act, escapeText } from "./ui"
import { RefreshCw, GitBranch, Columns2, ArrowLeftRight, FileText, Search } from "lucide"
import { glyphs, rings, symbol, usagePanel } from "./rail"
import { pip, reduced } from "./pip"
import { tourBar, mountTour } from "./tour"
import "./preview.css"
const groups = [
    [
        "Review requested",
        [
            [248, "Add keyboard shortcuts to command menu", "In review", "web", "pass", "⌘ K now opens the command menu from any page."],
            [193, "Fix token refresh on session expiry", "In review", "api", "pending", "Refresh the session before retrying the original request."],
        ],
    ],
    [
        "orbit / web",
        [
            [241, "Redesign project settings", "In progress", "web", "", "Keep project members and permissions in separate tabs."],
            [252, "Update settings navigation", "Ready", "web", "pass", "Links to team settings now preserve the active tab."],
            [236, "Support custom themes", "Todo", "web", "", "Let each workspace pick its own accent color."],
        ],
    ],
    [
        "orbit / api",
        [
            [187, "Cache user permissions", "In review", "api", "fail", "The cache invalidation test failed after a role change."],
            [182, "Add workspace invitations", "Todo", "api", "", "Invite a teammate by email and assign their starting role."],
        ],
    ],
]

const pages = ["Home", "Chat", "Notes", "Actions", "Docker", "Notifications", "Settings", "Profile"]
const rail = pages
    .map(
        (name) =>
            (name === "Notifications" ? rings : "") +
            act(
                "page:" + name,
                name === "Profile"
                    ? '<span class="avatar">A</span>'
                    : `<svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path fill-rule="evenodd" d="${glyphs[name.toLowerCase()]}"/></svg>`,
                "",
                name
            )
    )
    .join("")
export function preview() {
    return `<section class="try" aria-label="Interactive Diffy preview with sample data">${tourBar()}<div class="frame">
 <div class="window" tabindex="0">
 <div class="bar"><span class="traffic" aria-hidden="true"><i></i><i></i><i></i></span><div class="strip"></div>${pip()}</div>
 <div class="workspace"><aside>${rail}<i class="marker"></i></aside><div class="chat-rail"></div><div class="panes"></div></div>
 <div class="overlay" hidden></div></div>
 </div></section>`
}

export function mountPreview() {
    const win = document.querySelector(".window")
    const strip = win.querySelector(".strip"),
        panes = win.querySelector(".panes"),
        overlay = win.querySelector(".overlay")
    const items = groups.flatMap((g) => g[1])
    const item = (id) => items.find((row) => String(row[0]) === id)
    const tabs = ["248", "241", "web"],
        history = ["Home"],
        future = [],
        collapsed = new Set(),
        expanded = new Set(),
        sections = {},
        scroll = {}
    const titles = { note: "Release checklist", note2: "Permissions API", note3: "Keyboard shortcuts", note4: "Retro · Sprint 18" }
    const notes = {
        note2: "Role changes must invalidate the cache. See #187.",
        note3: "⌘ K or Ctrl K opens the command menu.",
        note4: "Ship smaller pull requests and keep CI under two minutes.",
        note: "- [x] Review #248\n- [ ] Verify session refresh in #193",
    }
    const services = { "web-1": true, "postgres-1": true, "redis-1": false }
    const chats = {}
    function getChat(id) {
        return (chats[id] ??= {
            mode: id === "agent" ? "Agent" : "Ask",
            model: "Codex",
            project: id === "Chat" || id === "metrics" ? "" : id === "permissions" ? "orbit/api" : "orbit/web",
            folder: "",
            full: false,
            effort: { Codex: 0, "Claude Code": 0 },
            context: [],
            prompt: "",
            log: {},
        })
    }
    let chart = "Heatmap"
    const options = {},
        done = {},
        decisions = {},
        comments = {}
    let sort = "Recent",
        view = "List",
        dockerTab = "Containers",
        runs = "All",
        settingsTab = "Appearance"
    let active = "Home",
        filter = "",
        split = [],
        drag = "",
        unread = 2,
        provider = "Codex"
    const chatRail = mountChatRail(win, views.threads, show, modal, hide)
    function label(id) {
        if (id === "web" || id === "api") return "orbit/" + id
        if (id in views.threads) return views.threads[id][0]
        if (id.startsWith("review")) return "Review #" + id.slice(6) + "  " + item(id.slice(6))[1]
        if (id in notes) return titles[id] || "Untitled"
        if (item(id)) return item(id)[1]
        return id
    }
    function glyph(id) {
        return id in views.threads
            ? "discussion"
            : id in notes
              ? "note"
              : item(id)
                ? item(id)[4]
                    ? "pr"
                    : "issue"
                : id.startsWith("review")
                  ? "review-tab"
                  : "repo"
    }
    function tab(id) {
        const title = escapeText(label(id))
        return `<div class="tab ${active === id ? "active" : ""}" draggable="true" data-id="${id}">
 ${act("open:" + id, symbol(glyph(id)) + `<span>${title}</span>`)}
 ${act("close:" + id, symbol("close"), "close", "Close tab")}</div>`
    }
    function tabList() {
        return tabs
            .map((id) => {
                if (!split.includes(id)) return tab(id)
                if (id !== split[0]) return ""
                return `<div class="paired ${split.includes(active) ? "focused" : ""}">${split.map(tab).join("")}${act("swap", icon(ArrowLeftRight), "", "Swap sides")}${act("ungroup", icon(Columns2), "", "Ungroup tabs")}</div>`
            })
            .join("")
    }
    // Keep each repository tree and chat card where it was when switching tabs.
    const paneState = new Map()
    function saveScroll() {
        for (const pane of panes.children) {
            const id = pane.dataset.id
            scroll[id] = pane.scrollTop
            if (!(id in views.threads || ["Chat", "web", "api"].includes(id))) continue
            paneState.set(id, {
                chatTop: pane.querySelector(".chat-scroll")?.scrollTop,
                folds: Array.from(pane.querySelectorAll("details"), (node) => node.open),
                series: Array.from(pane.querySelectorAll("[data-series]"), (node) => node.checked),
                choices: Array.from(pane.querySelectorAll("[data-pick]"), (node) => node.getAttribute("aria-pressed") === "true"),
            })
        }
    }
    function restorePane(pane) {
        const state = paneState.get(pane.dataset.id)
        if (state) {
            pane.querySelectorAll("details").forEach((node, i) => {
                if (i < state.folds.length) node.open = state.folds[i]
            })
            pane.querySelectorAll("[data-series]").forEach((node, i) => {
                if (state.series[i] === false) {
                    node.checked = false
                    node.dispatchEvent(new Event("change", { bubbles: true }))
                }
            })
            pane.querySelectorAll("[data-pick]").forEach((node, i) => {
                if (state.choices[i]) node.setAttribute("aria-pressed", "true")
            })
            pane.querySelectorAll(".build-chart").forEach(updateAnswer)
            const chat = pane.querySelector(".chat-scroll")
            if (chat) chat.scrollTop = state.chatTop || 0
        }
        pane.scrollTop = scroll[pane.dataset.id] || 0
    }
    function bar() {
        const old = new Map([...strip.querySelectorAll(".tab")].map((t) => [t.dataset.id, t.getBoundingClientRect()]))
        strip.innerHTML = tabs.length ? act("back", symbol("left"), "", "Back") + act("forward", symbol("right"), "", "Forward") + tabList() : ""
        if (tabs.length) {
            strip.firstElementChild.disabled = history.length < 2
            strip.children[1].disabled = !future.length
            // Keep the accessible labels without native hover tooltips.
            for (const button of strip.querySelectorAll("[title]")) button.removeAttribute("title")
            for (const t of strip.querySelectorAll(".tab")) {
                const prev = old.get(t.dataset.id),
                    rect = t.getBoundingClientRect()
                if (!reduced.matches)
                    t.animate(
                        prev
                            ? [
                                  { transform: `translateX(${prev.x - rect.x}px)`, width: prev.width + "px" },
                                  { transform: "none", width: rect.width + "px" },
                              ]
                            : [
                                  { transform: "translateY(6px)", opacity: 0 },
                                  { transform: "none", opacity: 1 },
                              ],
                        { duration: 180, easing: "cubic-bezier(.16,1,.3,1)" }
                    )
            }
        }
        const selected = strip.querySelector(".tab.active")
        if (selected && strip.scrollWidth > strip.clientWidth) {
            const tab = selected.getBoundingClientRect(),
                bounds = strip.getBoundingClientRect()
            if (tab.left < bounds.left) strip.scrollLeft -= bounds.left - tab.left
            else if (tab.right > bounds.right) strip.scrollLeft += tab.right - bounds.right
        }
        const rail = win.querySelector("aside")
        for (const b of rail.querySelectorAll("button:not(.usage)")) {
            const on = b.title === (active in views.threads ? "Chat" : active)
            b.setAttribute("aria-pressed", on)
            b.classList.toggle("unread", b.title === "Notifications" && !!unread)
            if (on) rail.querySelector(".marker").style.top = b.offsetTop + 6 + "px"
        }
        rail.querySelector(".marker").hidden = !pages.includes(active) && !(active in views.threads)
        chatRail.render(active)
    }
    function show(id, record = true, pair = false) {
        const hadFocus = win.contains(document.activeElement)
        const changed = active !== id
        saveScroll()
        if (!(id in views.threads) && !pages.includes(id) && !tabs.includes(id)) tabs.push(id)
        if (pair && tabs.includes(active) && active !== id && tabs.includes(id)) {
            tabs.splice(tabs.indexOf(id), 1)
            tabs.splice(tabs.indexOf(active) + 1, 0, id)
            split = [active, id]
        }
        if (record && active !== id) {
            history.push(id)
            future.length = 0
        }
        active = id
        hide()
        bar()
        panes.innerHTML = (split.includes(id) ? split : [id])
            .map((key) => `<div class="screen" data-id="${key}"><div class="content">${content(key)}</div></div>`)
            .join("")
        for (const pane of panes.children) restorePane(pane)
        if (hadFocus && !win.contains(document.activeElement)) win.focus({ preventScroll: true })
        if (changed && !reduced.matches) {
            const page = [...panes.children].find((p) => p.dataset.id === id)
            page.classList.add("wave")
        }
    }
    function close(id) {
        const i = tabs.indexOf(id)
        if (i < 0) return
        const old = strip.querySelector(`.tab[data-id="${id}"]`)
        if (old && !reduced.matches) {
            const ghost = old.cloneNode(true),
                bounds = old.getBoundingClientRect(),
                root = win.getBoundingClientRect()
            ghost.inert = true
            ghost.className = "exit-tab"
            Object.assign(ghost.style, { left: bounds.left - root.left + "px", top: bounds.top - root.top + "px", width: bounds.width + "px" })
            win.append(ghost)
            ghost.animate([{ opacity: 1 }, { opacity: 0, transform: "translateY(6px) scale(.93)" }], 180).onfinish = () => ghost.remove()
        }
        tabs.splice(i, 1)
        if (split.includes(id)) split = []
        for (const stack of [history, future]) for (let n = stack.length - 1; n >= 0; n--) if (stack[n] === id) stack.splice(n, 1)
        show(active === id ? history.at(-1) || "Home" : active, false)
    }
    const detail = (row, key) => {
        const [id, title, state, repo, ci, body] = row
        const selected = sections[key] || (ci === "fail" ? "Pipeline" : "Description")
        if (key.startsWith("review")) return views.review(row, drafts[key], decisions[id] || "Comment", done)
        let view = views.description(row, done)
        if (selected === "History")
            view =
                '<div class="conversation-list">' +
                ["Can we add a regression test for this?", "Added in the latest commit.", ...(comments[id] || [])]
                    .map(
                        (c, i) =>
                            "<div><b>" +
                            (i === 1 ? "Sam" : "Alex") +
                            "</b><small> · " +
                            (i === 0 ? "2h ago" : i === 1 ? "12m ago" : "Just now") +
                            "</small><p>" +
                            escapeText(c) +
                            "</p></div>"
                    )
                    .join("") +
                '</div><form data-form="comment" data-id="' +
                id +
                '"><input required aria-label="Comment" placeholder="Leave a comment"><button class="primary">Comment</button></form>'
        if (selected === "Changes") view = views.diff(id)
        if (selected === "Pipeline") view = views.pipeline(row)
        const sectionsForRow = ci ? ["Description", "History", "Changes", "Pipeline"] : ["Description", "History"]
        const nav = sectionsForRow
            .map((name) => {
                const suffix =
                    name === "History"
                        ? "<b>" + (2 + (comments[id]?.length || 0)) + "</b>"
                        : name === "Changes"
                          ? "<b>1</b>"
                          : name === "Pipeline"
                            ? `<i class="ci ${ci}"></i>`
                            : ""
                return act("section:" + key + ":" + name, name + suffix, selected === name ? "chosen" : "")
            })
            .join("")
        return `<div class="subnav">${key.startsWith("inline") ? "" : '<span class="avatar">A</span>'}${nav}</div>
 <div class="meta">${key.startsWith("inline") ? "@alex · Updated 12m ago" : ci === "pass" ? "Checks passed" : ci === "fail" ? "Checks failed" : ""} ${ci && key.startsWith("inline") ? `<code>${icon(GitBranch)} ${repo}/${id} → main</code><ins>+32</ins><del>−9</del>` : ""}
 ${id === 241 ? act("open:252", "#252 Navigation", "mini") : act(ci ? "open:review" + id : "build:" + id, ci ? "Start review" : "Build", "primary")}</div>
 <div class="description">${view}</div>`
    }
    const drafts = {}
    function row(r, review = false) {
        const [id, title, state, repo, ci] = r
        const open = expanded.has(id)
        return `<div class="task ${id === 252 ? "nested" : ""}"><div class="line" data-do="expand:${id}">${symbol(ci ? "pr" : "issue")}
 ${review ? act("open:" + repo, "orbit/" + repo, "repo") : ""}<small>#${id}</small>
 ${act("open:" + id, `<strong>${escapeText(title)}</strong>`, "link")}
 <span class="status">${id === 252 ? "" : act("status:" + id, state, "badge " + state)}</span>
 <span class="ci ${ci}" title="${ci}"></span>${act("expand:" + id, symbol("right"), "arrow " + (open ? "down" : ""), open ? "Collapse" : "Expand")}</div>
 ${open ? `<div class="detail">${detail(r, "inline" + id)}</div>` : ""}</div>`
    }
    function home() {
        const counts = [items.filter((r) => !r[4]).length, items.filter((r) => r[4]).length - groups[0][1].length, groups[0][1].length]
        const tools = `<div class="tools">${["Issues", "Pull requests", "Reviews"].map((f, i) => act("filter:" + f, `${f}<b>${counts[i]}</b>`, filter === f ? "chosen" : "")).join("")}${act("new", "+ New issue", "primary mini")}${act("refresh", icon(RefreshCw), "", "Refresh")}</div>`
        return (
            tools +
            groups
                .map(([name, rows], i) => {
                    if ((options["orbit/" + rows[0][3]] === false && i !== 0) || (!i && options["Review requested"] === false)) return ""
                    if (filter && (i === 0) !== (filter === "Reviews")) return ""
                    const visible = rows
                        .filter((r) => options["Show linked pull requests"] !== false || r[0] !== 252 || filter === "Pull requests")
                        .filter((r) => (filter === "Issues" ? !r[4] || r[0] === 252 : filter === "Pull requests" ? r[4] : true))
                    if (!visible.length) return ""
                    const prs = visible.filter((r) => r[4]).length,
                        issues = visible.length - prs
                    return `<section class="group"><div class="grouphead" data-do="fold:${i}">${act("fold:" + i, symbol("right"), "arrow " + (collapsed.has(i) ? "" : "down"), "Toggle " + name)}${symbol(i ? "repo" : "pr")}
 ${act(i ? "open:" + rows[0][3] : "fold:0", name, "link")}<small>${issues ? issues + (issues === 1 ? " issue" : " issues") : ""} ${prs ? prs + (prs === 1 ? " PR" : " PRs") : ""}</small></div>
 <div class="fold ${collapsed.has(i) ? "shut" : ""}"><div>${visible.map((r) => row(r, !i)).join("")}</div></div></section>`
                })
                .join("")
        )
    }
    function content(id) {
        if (id === "Home") return home()
        if (item(id)) return views.itemPage(item(id), item, detail)
        if (id.startsWith("review")) return detail(item(id.slice(6)), id)
        if (id in notes)
            return (
                '<input data-title="' +
                id +
                '" class="note-title" aria-label="Note title" placeholder="Untitled" value="' +
                escapeText(titles[id] || "") +
                '"><textarea class="editor" data-note="' +
                id +
                '" aria-label="Note" placeholder="Write in Markdown…">' +
                escapeText(notes[id]) +
                "</textarea>"
            )
        if (id in views.threads || id === "Chat") return views.chatPage(id, getChat(id))
        switch (id) {
            case "web":
            case "api":
                return views.repository(id, items)
            case "Notes":
                return views.notesList(notes, label, sort, view)
            case "Actions":
                return views.actions(items, runs)
            case "Docker":
                return views.docker(services, dockerTab)
            case "Profile":
                return views.profile(chart)
        }
    }
    function notificationPanel() {
        overlay.className = "overlay floating"
        overlay.hidden = false
        overlay.innerHTML = '<div class="inbox">' + views.inbox(items, unread) + "</div>"
        win.querySelector("[title=Notifications]").setAttribute("aria-pressed", "true")
    }
    function configure(name) {
        const drawer = overlay.querySelector(".preferences")
        if (drawer && settingsTab === name) return
        settingsTab = name
        const content = views.settings(name, provider, document.documentElement, options)
        if (drawer) {
            drawer.innerHTML = content
            return
        }
        overlay.className = "overlay settings-overlay"
        overlay.hidden = false
        overlay.innerHTML = '<div class="preferences">' + content + "</div>"
        win.querySelector("[title=Settings]").setAttribute("aria-pressed", "true")
    }
    function hide() {
        overlay.className = "overlay"
        win.querySelectorAll("aside [title=Notifications],aside [title=Settings]").forEach((b) => b.setAttribute("aria-pressed", "false"))
        overlay.hidden = true
        overlay.replaceChildren()
    }
    function modal(body) {
        hide()
        overlay.hidden = false
        overlay.innerHTML = `<div class="popup">${body}</div>`
        overlay.querySelector("input,button")?.focus()
    }
    function command() {
        modal(`<input type="search" aria-label="Search Diffy" placeholder="Search or run a command…"><div class="results"></div>`)
        const input = overlay.querySelector("input")
        const choices = [
            ["new", "New issue"],
            ["open:review248", "Review next PR"],
            ...items.map((r) => ["open:" + r[0], label(String(r[0]))]),
            ...pages.map((p) => ["page:" + p, p]),
        ]
        input.oninput = () =>
            (overlay.querySelector(".results").innerHTML =
                choices
                    .filter(([, text]) => text.toLowerCase().includes(input.value.toLowerCase()))
                    .map(([key, text]) => act(key, escapeText(text), "entry"))
                    .join("") || "<p>No results</p>")
        input.oninput()
        input.onkeydown = (e) => {
            if (e.key === "Enter") overlay.querySelector("button")?.click()
        }
    }
    const toggle = (set, key) => (set.has(key) ? set.delete(key) : set.add(key))
    win.onmousedown = (e) => {
        if (e.button === 1 && e.target.closest('.tab,[data-do^="open:"]')) e.preventDefault()
    }
    win.onauxclick = (e) => {
        if (e.button !== 1) return
        const tab = e.target.closest(".tab"),
            id = e.target.closest('[data-do^="open:"]')?.dataset.do.slice(5)
        if (tab) close(tab.dataset.id)
        else if (id && !(id in views.threads) && !tabs.includes(id)) {
            tabs.push(id)
            bar()
        }
    }
    win.onclick = (e) => {
        if (e.target === overlay) {
            hide()
            win.focus({ preventScroll: true })
            return
        }
        const pane = e.target.closest(".screen")
        if (pane && pane.dataset.id !== active) {
            active = pane.dataset.id
            history.push(active)
            future.length = 0
            bar()
        }
        const target = e.target.closest("[data-do]")
        if (!target) return
        const [action, id, arg] = target.dataset.do.split(":")
        const chat = getChat(["ask", "build", "runChat"].includes(action) ? "Chat" : active)
        switch (action) {
            case "rail":
                return chatRail.action(id, arg)
            case "runMenu":
                return modal(act("loadRuns", "Refresh", "entry") + act("moreRuns", "Load more repositories", "entry"))
            case "loadRuns":
                runs = "All"
                break
            case "moreRuns":
                return modal("<p>All demo repositories loaded.</p>" + act("dismiss", "Close", "mini"))
            case "chart":
                chart = id
                break
            case "settings":
                return configure(id)
            case "usage":
                provider = id
                if (target.closest(".subscription")) {
                    for (const button of overlay.querySelectorAll(".subscription [data-do^='usage:']")) {
                        button.className = button === target ? "primary" : "mini"
                    }
                    overlay.querySelector(".limits").outerHTML = usagePanel(provider)
                    return
                }
                return configure("AI")
            case "dismiss":
                hide()
                win.focus({ preventScroll: true })
                return
            case "open":
            case "page":
                if (id === "Chat") return chatRail.resume()
                if (id === "Notifications") {
                    hide()
                    return notificationPanel()
                }
                if (id === "Settings") {
                    hide()
                    return configure(settingsTab)
                }
                return show(id, true, e.ctrlKey || e.metaKey)
            case "ask":
            case "build":
            case "runChat":
                chat.context = [
                    { kind: item(id) ? (item(id)[4] ? "pr" : "issue") : "source", name: item(id) ? "#" + id + " " + label(id) : label(id) },
                ]
                if (item(id) && !chat.folder) chat.project = "orbit/" + item(id)[3]
                chat.mode = action === "build" ? "Agent" : "Ask"
                chat.prompt =
                    action === "build"
                        ? "Implement this issue"
                        : action === "runChat"
                          ? "Explain this workflow run"
                          : "Summarize this " + (item(id) ? "change" : "repository")
                show("Chat")
                win.querySelector(".composer input").focus()
                return
            case "attach": {
                const input = document.createElement("input")
                input.type = "file"
                input.multiple = true
                input.onchange = () => {
                    for (const file of input.files) chat.context.push({ kind: "file", name: file.name })
                    show(active, false)
                }
                input.click()
                return
            }
            case "sources":
                return modal(
                    "<h4>" +
                        (id === "pr" ? "Pull requests" : "Issues") +
                        "</h4>" +
                        items
                            .filter((r) => Boolean(r[4]) === (id === "pr"))
                            .map((r) => act("context:" + r[0], "#" + r[0] + " " + escapeText(r[1]), "entry"))
                            .join("")
                )
            case "context": {
                const name = "#" + id + " " + label(id)
                if (!chat.context.some((c) => c.name === name)) chat.context.push({ kind: item(id)[4] ? "pr" : "issue", name })
                if (!chat.project && !chat.folder) chat.project = "orbit/" + item(id)[3]
                break
            }
            case "detach":
                chat.context.splice(Number(id), 1)
                break
            case "mode":
                return modal(
                    ["Ask", "Plan", "Agent"].map((m) => act("selectMode:" + m, m, "entry")).join("") +
                        (chat.mode === "Agent" ? act("access", "Full access · " + (chat.full ? "On" : "Off"), "entry") : "")
                )
            case "selectMode":
                chat.mode = id
                break
            case "access":
                if (!chat.full)
                    return modal(
                        "<h4>Full access</h4><p>This setting applies only to the simulated agent in this preview.</p>" +
                            act("allowAccess", "Enable full access", "primary") +
                            act("dismiss", "Cancel", "mini")
                    )
                chat.full = false
                break
            case "allowAccess":
                chat.full = true
                break
            case "model":
                modal(views.modelMenu(chat))
                overlay.classList.add("model-overlay")
                return
            case "selectModel":
                chat.model = id
                break
            case "project":
            case "folder":
                return modal(
                    "<h4>" +
                        (action === "project" ? "Repository" : "Demo folder") +
                        "</h4>" +
                        ["web", "api"]
                            .map((name) => act("workspace:" + action + ":" + name, (action === "project" ? "orbit/" : "~/Projects/") + name, "entry"))
                            .join("") +
                        (chat[action] ? act("workspace:clear", action === "project" ? "Clear repository" : "Clear folder", "entry") : "")
                )
            case "workspace":
                chat.project = id === "project" ? "orbit/" + arg : ""
                chat.folder = id === "folder" ? arg : ""
                break
            case "prompt":
                chat.mode = id === "Build" ? "Agent" : "Ask"
                chat.prompt = {
                    Build: "Implement the following change: ",
                    Explore: "Explain how this code works and highlight the important dependencies.",
                    Review: "Identify risks and missing tests in the selected code.",
                }[id]
                show(active, false)
                win.querySelector(".composer input").focus()
                return
            case "decision":
                decisions[id] = arg
                break
            case "copy":
                return modal(
                    "<h4>GitHub · Preview link</h4><p>github.com/orbit/" +
                        (item(id) ? item(id)[3] + (item(id)[4] ? "/pull/" : "/issues/") + id : id) +
                        "</p>" +
                        act("dismiss", "Close", "mini")
                )
            case "readme":
                return modal(
                    "<h3>orbit/" +
                        id +
                        "</h3><p>Install dependencies with npm ci. Start the development server with npm run dev.</p>" +
                        act("dismiss", "Close", "mini")
                )
            case "file":
                return modal(views.diff(id) + act("dismiss", "Close", "mini"))
            case "view":
                view = id
                break
            case "sort":
                sort = id
                break
            case "import": {
                const input = document.createElement("input")
                input.type = "file"
                input.accept = ".md"
                input.onchange = async () => {
                    const file = input.files[0]
                    if (!file) return
                    if (file.size > 500000) return modal("<p>Choose a Markdown file under 500 KB for this preview.</p>")
                    const key = "note" + (Object.keys(notes).length + 1)
                    notes[key] = await file.text()
                    titles[key] = file.name.replace(/.md$/i, "")
                    show(key)
                }
                input.click()
                return
            }
            case "runs":
                runs = id
                break
            case "docker":
                dockerTab = id
                break
            case "power":
                for (const name in services) services[name] = id === "start"
                break
            case "inspect":
                return modal(
                    "<h3>" +
                        id +
                        "</h3><p>Compose · orbit</p><pre>" +
                        (services[id] ? "Service started\nListening for connections…" : "Exited with code 0") +
                        "</pre>" +
                        act("service:" + id, services[id] ? "Stop" : "Start", "mini")
                )
            case "help":
                return modal(
                    "<h3>Keyboard shortcuts</h3><p>Ctrl K · Search and commands</p><p>N · New issue</p><p>Alt ← / → · Navigate tabs</p>" +
                        act("dismiss", "Close", "mini")
                )
            case "signout":
                return modal(
                    "<h3>Preview account</h3><p>This demo uses local examples. No GitHub account is signed in.</p>" + act("dismiss", "Close", "mini")
                )
            case "close":
                return close(id)
            case "others":
                tabs.splice(0, tabs.length, id)
                split = []
                history.splice(0, history.length, "Home")
                future.length = 0
                return show(id)
            case "closeAll":
                tabs.length = 0
                split = []
                history.splice(0, history.length, "Home")
                future.length = 0
                return show("Home", false)
            case "back":
                if (history.length > 1) {
                    future.push(history.pop())
                    show(history.at(-1), false)
                }
                return
            case "forward":
                if (future.length) {
                    history.push(future.pop())
                    show(history.at(-1), false)
                }
                return
            case "swap":
                split.reverse()
                break
            case "ungroup":
                split = []
                break
            case "search":
                return command()
            case "filter":
                filter = filter === id ? "" : id
                break
            case "fold": {
                toggle(collapsed, +id)
                const group = target.closest(".group")
                group.querySelector(".fold").classList.toggle("shut")
                group.querySelector(".arrow").classList.toggle("down")
                return
            }
            case "expand": {
                toggle(expanded, +id)
                const task = target.closest(".task")
                if (expanded.has(+id)) task.insertAdjacentHTML("beforeend", `<div class="detail">${detail(item(id), "inline" + id)}</div>`)
                else task.querySelector(".detail")?.remove()
                const arrow = task.querySelector(".arrow")
                arrow.classList.toggle("down")
                arrow.title = expanded.has(+id) ? "Collapse" : "Expand"
                arrow.setAttribute("aria-label", arrow.title)
                return
            }
            case "section":
                sections[id] = arg
                break
            case "status":
                return modal(
                    "<h4>Project status</h4>" +
                        ["Todo", "In progress", "In review", "Ready"].map((s) => act("change:" + id + ":" + s, s, "entry")).join("")
                )
            case "change":
                item(id)[2] = arg
                break
            case "refresh":
                target.querySelector("svg").classList.remove("spin")
                void target.offsetWidth
                target.querySelector("svg").classList.add("spin")
                return
            case "new":
                return modal(
                    `<form data-form="issue"><h3>New issue</h3><p>orbit/web</p><input required maxlength="80" aria-label="Issue title" placeholder="Title"><textarea aria-label="Description" placeholder="Description"></textarea><small>Created only in this preview.</small><button class="primary">Create issue</button></form>`
                )
            case "note": {
                const key = "note" + (Object.keys(notes).length + 1)
                notes[key] = ""
                show(key)
                panes.querySelector(".editor").focus()
                return
            }
            case "run":
                sections[id] = "Pipeline"
                return show(id)
            case "rerun":
                item(id)[4] = "pass"
                break
            case "approve":
                item(id)[2] = decisions[id] === "Approve" ? "Ready" : decisions[id] === "Request changes" ? "In progress" : item(id)[2]
                ;(comments[id] ??= []).push((decisions[id] || "Comment") + " · " + (drafts["review" + id] || "Review submitted"))
                drafts["review" + id] = ""
                sections[id] = "History"
                return show(id)
            case "service":
                services[id] = !services[id]
                break
            case "read":
                unread = 0
                bar()
                return notificationPanel()
            case "theme":
            case "color": {
                setAppearance(action, id)
                if (action === "color") target.querySelector("span").append(overlay.querySelector(".swatches svg"))
                for (const button of target.parentElement.children) {
                    button.setAttribute("aria-pressed", String(button === target))
                    if (action === "theme") button.classList.toggle("selected", button === target)
                }
                return
            }
        }
        show(active, false)
    }
    win.oninput = (e) => {
        const { note, draft, title, task, option } = e.target.dataset
        if (e.target.matches("[data-effort]")) {
            const chat = getChat(active)
            const n = e.target.valueAsNumber
            chat.effort[chat.model] = n
            const level = views.efforts[chat.model][n]
            e.target.setAttribute("aria-valuetext", level)
            e.target.parentElement.style.setProperty("--level", n / Number(e.target.max))
            overlay.querySelector("output").textContent = level
            panes.querySelector('.screen[data-id="' + active + '"] [data-current-effort]').textContent = level
        }
        if (e.target.matches(".composer input")) getChat(e.target.closest(".screen").dataset.id).prompt = e.target.value
        if (task) done[task] = e.target.checked
        if (option) {
            options[option] = e.target.checked
            if (active === "Home") panes.querySelector(".content").innerHTML = home()
        }
        if (title) {
            titles[title] = e.target.value
            bar()
        }
        if (e.target.matches("[data-notes]")) {
            const list = win.querySelectorAll(".note-list button")
            for (const btn of list) btn.hidden = !btn.textContent.toLowerCase().includes(e.target.value.toLowerCase())
            win.querySelector(".no-notes").hidden = [...list].some((b) => !b.hidden)
        }
        if (note) notes[note] = e.target.value
        if (draft) drafts[draft] = e.target.value
    }
    win.onsubmit = (e) => {
        e.preventDefault()
        const form = e.target,
            value = form.querySelector("input").value.trim()
        if (!value) return
        if (form.dataset.form === "comment") {
            ;(comments[form.dataset.id] ??= []).push(value)
            return show(active, false)
        }
        if (form.dataset.form === "chat") {
            let key = form.closest(".screen").dataset.id
            const chat = getChat(key)
            const q = [...chat.context.map((c) => c.name), value].join(" · ")
            const type = /chart|build time|diagram|graph/i.test(q)
                ? "metrics"
                : /parallel|agents|split|implement/i.test(q)
                  ? "agent"
                  : /shortcut|review|#248/i.test(q)
                    ? "analysis"
                    : "context"
            const mentioned = item(q.match(/#([0-9]+)/)?.[1])
            const answer =
                views.threads[type]?.[2] ||
                (mentioned
                    ? mentioned[5] + " Status: " + mentioned[2] + "."
                    : "This local demo can compare build times, split work across agents or review #248. Try “Show build times in a chart”.")
            if (key === "Chat") {
                key = "conversation" + Object.keys(views.threads).length
                views.threads[key] = [value.slice(0, 40), q, answer, type]
                chatRail.add(key, chat.project || chat.folder)
                chats[key] = { ...chat, effort: { ...chat.effort }, context: [], prompt: "", log: {} }
            } else (chat.log[key] ??= []).push([q, answer, type])
            chat.context = []
            chat.prompt = ""
            show(key)
            const list = win.querySelector('[data-id="' + key + '"].screen .chat-scroll')
            list.scrollTop = list.scrollHeight
            return
        }
        const r = [Math.max(...items.map((r) => r[0])) + 1, value, "Todo", "web", "", form.querySelector("textarea").value]
        items.push(r)
        groups[1][1].unshift(r)
        filter = ""
        collapsed.delete(1)
        show("Home")
        panes.firstElementChild.scrollTop = 0
    }
    win.onkeydown = (e) => {
        const mod = e.ctrlKey || e.metaKey
        if (e.key === "Escape") {
            if (!overlay.hidden) {
                hide()
                win.focus({ preventScroll: true })
            } else if (chatRail.dismiss()) return
            else if (tabs.includes(active)) strip.querySelector("[data-do=back]")?.click()
            return
        }
        if (mod && e.key === "k") {
            e.preventDefault()
            command()
            return
        }
        if (e.target.matches("input,textarea") || !overlay.hidden) return
        if (e.altKey && ["ArrowLeft", "ArrowRight"].includes(e.key)) {
            e.preventDefault()
            strip.querySelector(e.key === "ArrowLeft" ? "[data-do=back]" : "[data-do=forward]")?.click()
        }
        if (mod && e.key === "w" && tabs.includes(active)) {
            e.preventDefault()
            close(active)
        }
        if (mod && e.key === "Tab" && tabs.length) {
            e.preventDefault()
            show(tabs[(tabs.indexOf(active) + (e.shiftKey ? -1 : 1) + tabs.length) % tabs.length])
        }
        if (!mod && e.key === "n" && active === "Home") win.querySelector("[data-do=new]").click()
        if (!mod && e.key === "r" && active === "Home") win.querySelector("[data-do=refresh]").click()
    }
    strip.oncontextmenu = (e) => {
        e.preventDefault()
        const id = e.target.closest(".tab")?.dataset.id
        if (!tabs.length) return
        modal(
            (id ? act("close:" + id, "Close tab", "entry") + (tabs.length > 1 ? act("others:" + id, "Close other tabs", "entry") : "") : "") +
                act("closeAll", "Close all tabs", "entry")
        )
    }
    strip.ondragstart = (e) => {
        drag = e.target.closest(".tab").dataset.id
        e.dataTransfer.setData("text/plain", drag)
    }
    function groupDrop(t, e) {
        const r = t.getBoundingClientRect()
        return tabs.indexOf(drag) < tabs.indexOf(t.dataset.id) ? e.clientX < r.left + r.width / 2 : e.clientX > r.left + r.width / 2
    }
    strip.ondragover = (e) => {
        const t = e.target.closest(".tab")
        if (!drag || !t) return
        e.preventDefault()
        for (const n of strip.querySelectorAll(".drop,.pair")) n.classList.remove("drop", "pair")
        if (drag !== t.dataset.id) t.classList.add(groupDrop(t, e) ? "pair" : "drop")
    }
    strip.ondrop = (e) => {
        e.preventDefault()
        const t = e.target.closest(".tab")
        if (!drag || !t || t.dataset.id === drag) return
        const id = t.dataset.id,
            index = tabs.indexOf(id)
        if (groupDrop(t, e)) {
            show(id)
            show(drag, true, true)
        } else {
            const moving = split.includes(drag) ? split : [drag]
            if (!moving.includes(id)) {
                for (const key of moving) tabs.splice(tabs.indexOf(key), 1)
                const at = split.includes(id) ? (index < tabs.indexOf(split[0]) ? tabs.indexOf(split[0]) : tabs.indexOf(split[1]) + 1) : index
                tabs.splice(at, 0, ...moving)
                bar()
            }
        }
    }
    strip.ondragend = () => {
        drag = ""
        for (const n of strip.querySelectorAll(".drop,.pair")) n.classList.remove("drop", "pair")
    }
    show("Home", false)
    mountTour(win, (id, section) => {
        if (section) sections[id] = section
        show(id)
    })
}
