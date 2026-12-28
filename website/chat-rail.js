import { ChevronDown, ChevronRight, ChevronLeft, Folder, GitBranch, Sparkles, Plus, MessageSquare, Terminal, Pin, Factory, Book } from "lucide"
import { icon, act, escapeText as esc } from "./ui"
import "./chat-rail.css"

export function mountChatRail(win, threads, show, modal, hide) {
    const rail = win.querySelector(".chat-rail")
    const narrow = matchMedia("(max-width: 900px)")
    const icons = [Folder, Book, GitBranch, Terminal, Sparkles, Pin, Factory]
    const order = ["web", "api"]
    const names = { web: "orbit/web", api: "orbit/api", general: "Chats" }
    const glyphs = { web: 0, api: 0 }
    const grouped = { agent: "web", analysis: "web", permissions: "api", metrics: "general" }
    const folded = new Set()
    const removed = new Map()
    let open = !narrow.matches,
        current,
        last = "Chat",
        drag,
        editing
    const projects = () => order.filter((k) => Object.values(grouped).includes(k))
    function toggle(value) {
        open = value
        rail.inert = !open
        win.classList.toggle("chats-open", open)
    }
    narrow.onchange = () => toggle(!narrow.matches)
    toggle(open)
    function render(id) {
        current = id
        if (id in threads || id === "Chat") {
            last = id
            if (narrow.matches) toggle(false)
        }
        draw()
    }
    function draw() {
        const top = rail.firstElementChild?.scrollTop || 0
        rail.innerHTML =
            `<div class="rail-scroll"><div class="rail-head"><b>Chats</b>${act("rail:new", icon(Plus), "", "New chat")}${act("rail:toggle", icon(ChevronLeft), "", "Hide chats")}</div>` +
            [...projects(), "general"]
                .map((key) => {
                    const project = key !== "general"
                    const rows = Object.keys(grouped)
                        .filter((k) => grouped[k] === key)
                        .map(
                            (k) =>
                                `<button draggable="true" data-thread="${k}" data-do="open:${k}" class="rail-row" aria-pressed="${current === k}" title="${esc(threads[k][0])}">${icon(MessageSquare)}<span>${esc(threads[k][0])}</span></button>`
                        )
                        .join("")
                    return `<div data-project="${key}"><button class="rail-heading" data-do="rail:fold:${key}" aria-expanded="${!folded.has(key)}" data-group="${key}" draggable="${project}">${project ? icon(icons[glyphs[key]]) : ""}<span>${esc(names[key])}</span>${icon(folded.has(key) ? ChevronRight : ChevronDown)}</button>${folded.has(key) ? "" : rows}</div>`
                })
                .join("") +
            "</div>"
        rail.firstElementChild.scrollTop = top
    }
    function move(id, key) {
        grouped[id] = key
        folded.delete(key)
        removed.delete(id)
        draw()
    }
    function reorder(from, to) {
        const i = order.indexOf(from),
            j = order.indexOf(to)
        if (i < 0 || j < 0) return
        order.splice(i, 1)
        order.splice(j, 0, from)
        draw()
    }
    rail.ondragstart = (e) => {
        drag = e.target.dataset
        e.dataTransfer.setData("text/plain", drag.thread || drag.group)
        e.dataTransfer.effectAllowed = "move"
    }
    rail.ondragover = (e) => {
        const target = e.target.closest("[data-group]")
        if (!target || !drag || (drag.group && target.dataset.group === "general")) return
        e.preventDefault()
        target.classList.add("drop")
    }
    rail.ondragleave = (e) => e.target.closest("[data-group]")?.classList.remove("drop")
    rail.ondragend = () => {
        drag = null
        rail.querySelectorAll(".drop").forEach((el) => el.classList.remove("drop"))
    }
    rail.ondrop = (e) => {
        const key = e.target.closest("[data-group]")?.dataset.group
        if (!drag || !key) return
        e.preventDefault()
        if (drag.thread) move(drag.thread, key)
        else reorder(drag.group, key)
        drag = null
    }
    rail.oncontextmenu = (e) => {
        const target = e.target.closest("[data-thread],[data-group]")
        if (!target || target.dataset.group === "general") return
        e.preventDefault()
        const { thread, group } = target.dataset
        editing = thread || group
        if (thread) {
            const choices = [...projects(), "general"].filter((k) => grouped[thread] !== k)
            if (removed.has(thread)) choices.push(removed.get(thread))
            return modal("<h4>Move to</h4>" + choices.map((k) => act("rail:move:" + k, esc(names[k]), "entry")).join(""))
        }
        const list = projects(),
            i = list.indexOf(group)
        modal(
            `<h4>Project name</h4><input aria-label="Project name" maxlength="60" value="${esc(names[group])}"><div class="rail-icons">${icons.map((svg, n) => act("rail:icon:" + n, icon(svg), glyphs[group] === n ? "chosen" : "", "Icon " + (n + 1))).join("")}</div>` +
                act("rail:save", "Save", "primary") +
                (i > 0 ? act("rail:order:" + list[i - 1], "Move up", "entry") : "") +
                (i < list.length - 1 ? act("rail:order:" + list[i + 1], "Move down", "entry") : "") +
                act("rail:remove", "Remove from sidebar", "entry")
        )
        win.querySelector(".popup input").onkeydown = (e) => {
            if (e.key === "Enter") action("save")
        }
    }
    function action(kind, key) {
        if (kind === "toggle") return toggle(!open)
        if (kind === "new") return show("Chat")
        if (kind === "fold") folded.has(key) ? folded.delete(key) : folded.add(key)
        if (kind === "move") move(editing, key)
        if (kind === "order") reorder(editing, key)
        if (kind === "icon") {
            glyphs[editing] = Number(key)
            win.querySelectorAll(".rail-icons button").forEach((b, i) => b.classList.toggle("chosen", i === Number(key)))
            return draw()
        }
        if (kind === "save") names[editing] = win.querySelector(".popup input").value.trim() || names[editing]
        if (kind === "remove")
            return modal(
                "<p>Move conversations to Chats? Files and chat history stay intact.</p>" +
                    act("rail:confirm", "Remove from sidebar", "entry") +
                    act("dismiss", "Cancel", "entry")
            )
        if (kind === "confirm") {
            for (const k in grouped)
                if (grouped[k] === editing) {
                    removed.set(k, editing)
                    grouped[k] = "general"
                }
            folded.delete("general")
        }
        hide()
        draw()
    }
    return {
        render,
        action,
        add(id, path) {
            move(id, path.split("/").pop() || "general")
        },
        resume() {
            show(last)
            toggle(true)
        },
        dismiss() {
            if (open && narrow.matches) {
                toggle(false)
                return true
            }
            return false
        },
    }
}
