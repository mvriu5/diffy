import { GitBranch, Check, ChartSpline, MessagesSquare, Network, RotateCcw, GitPullRequest, FileCode, ChevronDown } from "lucide"
import { icon } from "./ui"
import { pip } from "./pip"
import "./agents.css"

const workers = [
    ["Navigation", "settings.tsx", "32", "9", "Split the settings screen into two routes."],
    ["Permissions", "roles.ts", "18", "4", "Kept the permissions route restricted to admins."],
    ["Tests", "settings.spec.ts", "46", "2", "Covered direct links, redirects and keyboard navigation."],
]
const prompts = [
    [
        "Project chat",
        MessagesSquare,
        "What’s left to ship project settings?",
        "Ask about an issue, a pull request or a failed run. Open the linked work right from the answer.",
    ],
    [
        "Parallel agents",
        Network,
        "Split #241 across three agents.",
        "Give each agent its own task and Git worktree. Follow their progress together, then inspect each change.",
    ],
    [
        "Generated UI",
        ChartSpline,
        "Compare build times and let me pick what to optimize.",
        "Diffy can turn a reply into interactive charts, choices and controls. Select an option to continue the conversation.",
    ],
]
export function chart() {
    return `<div class="build-chart">
 <div class="chart-head"><b>Build time</b><label><input type="checkbox" checked data-series="cold">Cold</label><label><input type="checkbox" checked data-series="cached">Cached</label></div>
 <svg viewBox="0 0 420 125" role="img" aria-label="Build times in seconds. Cold builds went from 24 to 17 seconds and cached builds from 9 to 5.">
 ${[0, 10, 20].map((v) => `<text x="0" y="${102 - v * 4}">${v}s</text><path d="M32 ${98 - v * 4}H410" stroke="var(--line)"/>`).join("")}
 ${["Mon", "Tue", "Wed", "Thu"].map((day, i) => `<text x="${38 + 117 * i}" y="121" text-anchor="middle">${day}</text>`).join("")}
 ${[
     [24, 21, 23, 17],
     [9, 8, 7, 5],
 ]
     .map((values, j) => {
         const points = values.map((v, i) => [38 + 117 * i, 98 - v * 4])
         return `<g class="${j ? "cached" : "cold"}"><polygon points="38,99 ${points.join(" ")} 389,99" fill="currentColor" opacity=".09"/><polyline points="${points.join(" ")}" fill="none" stroke="currentColor" stroke-width="2.4" pathLength="1"/>${points.map(([x, y], i) => `<circle cx="${x}" cy="${y}" r="3.5" fill="currentColor"><title>${values[i]}s</title></circle>`).join("")}</g>`
     })
     .join("")}</svg>
 <div class="bench">Cold build <strong>24s → 17s</strong> <em>−29%</em></div>
 <b>Investigate next</b><div class="choices">${["Dependency cache", "Parallel jobs", "Bundle size"].map((v) => `<button type="button" aria-pressed="false" data-pick>${v}</button>`).join("")}</div>
 <div class="answer" aria-live="polite"></div></div>`
}
export function team() {
    return `<div class="team">${workers.map(([name, file, plus, minus, desc], i) => `<details style="--n:${i}"><summary>${icon(GitBranch)}<span>${name}<small>orbit/web · issue-241-${i + 1}</small></span><i></i>${icon(Check)}${icon(ChevronDown)}</summary><div>${desc}<code>${file} <ins>+${plus}</ins> <del>−${minus}</del></code></div></details>`).join("")}</div>`
}
function response(index) {
    if (index === 1) return "I’ll work on the routes, permissions and tests in parallel." + team()
    if (index === 2) return chart()
    return `The new routes are ready. The last review is still open.<div class="chat-links"><details open><summary>${icon(GitPullRequest)} #252 Update settings navigation ${icon(ChevronDown)}</summary><div>${icon(Check)} All checks passed · 1 review requested</div></details><details><summary>${icon(FileCode)} #241 Redesign project settings ${icon(ChevronDown)}</summary><div>Members and Permissions each need a shareable URL. The new routes are linked in #252.</div></details></div>`
}
export function agentSection() {
    return `<section class="block" id="agents"><h2>One chat. Parallel agents<span>.</span></h2>
 <div class="agent-grid"><div class="agent-copy">${prompts.map(([name, glyph, , desc], i) => `<button data-example="${i}" aria-pressed="${i === 1}">${icon(glyph)}<span><b>${name}</b><span>${desc}</span></span></button>`).join("")}</div>
 <div class="conversation"><div class="conversation-head">${icon(GitBranch)} orbit / web <small>Demo</small><button aria-label="Replay demo" title="Replay demo" data-replay>${icon(RotateCcw)}</button></div><div class="thread"></div></div></div></section>`
}
export function updateAnswer(card) {
    const replies = ["Compare lockfile changes against cache misses.", "Run lint and unit tests at the same time.", "Check which chunks grew since Monday."]
    card.querySelector(".answer").textContent = [...card.querySelectorAll("[data-pick]")]
        .map((btn, i) => (btn.getAttribute("aria-pressed") === "true" ? replies[i] : ""))
        .filter(Boolean)
        .join(" ")
}
export function mountAgents() {
    const root = document.querySelector("#agents")
    let current = 1
    function run(i) {
        current = i
        for (const button of root.querySelectorAll("[data-example]")) button.setAttribute("aria-pressed", String(+button.dataset.example === i))
        root.querySelector(".thread").innerHTML =
            `<div class="bubble">${prompts[i][2]}</div><div class="reply">${pip(i === 1 ? "build" : "idle")}<div>${response(i)}</div></div>`
    }
    const observer = new IntersectionObserver(
        ([entry]) => {
            if (entry.isIntersecting) {
                run(current)
                observer.disconnect()
            }
        },
        { threshold: 0.08 }
    )
    observer.observe(root)
    root.onclick = (e) => {
        const option = e.target.closest("[data-example]")
        if (option) run(+option.dataset.example)
        if (e.target.closest("[data-replay]")) run(current)
    }
    // Generated cards share the same controls in the section and the app preview.
    document.addEventListener("change", (e) => {
        const series = e.target.dataset.series
        if (series) e.target.closest(".build-chart").querySelector("." + series).style.display = e.target.checked ? "" : "none"
    })
    document.addEventListener("click", (e) => {
        const button = e.target.closest("[data-pick]")
        if (!button) return
        button.setAttribute("aria-pressed", String(button.getAttribute("aria-pressed") !== "true"))
        updateAnswer(button.closest(".build-chart"))
    })
}
