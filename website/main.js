import "./style.css"
import { featureSection, stageCard, mountSections, footer } from "./sections"
import { pip } from "./pip"

import {
    ArrowUpRight,
    ArrowDownToLine,
    CircleDot,
    GitPullRequest,
    GitMerge,
    Check,
    Bot,
    FileText,
    Container,
    Bell,
    Command,
    ChartNoAxesColumn,
    Plus,
    ChevronRight,
    GitBranch,
    CirclePlay,
    Menu,
} from "lucide"
import { preview, mountPreview } from "./preview"
import { icon } from "./ui"
import { agentSection, mountAgents } from "./agents"
import { privacySection } from "./privacy"
import { animateWave } from "./wave"
import "./cinema.css"
import "./appearance.css"
import { mountAppearance } from "./appearance"
import { mountMotion, mountStory, mountFinale } from "./motion"
import "./motion.css"

const repo = "https://github.com/mvriu5/gitboard"
const builds = repo + "/actions/workflows/desktop.yml?query=branch%3Amain+is%3Asuccess"
const guide = repo + "/blob/HEAD/docs/guide.md"
const mac =
    '<svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M17 1c.2 1.3-.5 2.8-1.3 3.8-.9 1-2.2 1.8-3.6 1.7-.2-1.3.5-2.8 1.4-3.8C14.3 1.8 15.9 1 17 1Zm4.4 16.3c-.5 1.4-1.1 2.5-2 3.7-1 1.4-2 2.3-3.5 2-1.2-.3-1.9-.9-3.6-.9-1.6 0-2.8 1-4 1C6 23.1 3 18.5 2.5 14.3 2 10.1 4.4 7 7.8 6.8c1.7-.1 3.1 1.1 4.4 1.1 1.2 0 3-1.3 4.9-1.2 1.7.1 3.2.7 4.2 2.2-3.8 2.3-3.2 6.9.1 8.4Z"/></svg>'
const win =
    '<svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M2 2h9.4v9.4H2zm10.6 0H22v9.4h-9.4zM2 12.6h9.4V22H2zm10.6 0H22V22h-9.4z"/></svg>'
const systems = [
    [
        "mac",
        "macOS",
        mac,
        "Apple silicon",
        "Diffy-macOS-ARM64.pkg",
        'Install <a href="https://cli.github.com/">GitHub CLI</a>, then open the package and follow the installer.',
    ],
    ["windows", "Windows", win, "64-bit (x64)", "Diffy-Windows-X64-Setup.exe", "Run the setup file. The installer includes GitHub CLI."],
]
const brand = `<a class="brand" href="/"><img src="/pip.png" alt="">Diffy</a>`
const header = `<header>${brand}<nav id="nav"><a href="/#features">Features</a><a href="/#workflow">Workflow</a><a href="/#agents">Agents</a><a href="/#faq">FAQ</a><a href="${repo}">GitHub ${icon(ArrowUpRight)}</a></nav><a class="get" href="/download/">Download ${icon(ArrowDownToLine)}</a><button class="menu" aria-label="Toggle navigation" aria-expanded="false" aria-controls="nav">${icon(Menu)}</button></header>`
const buttons = `<div class="buttons">${systems.map(([id, name, logo, , file]) => `<a class="btn ${id}" href="/download/?os=${id}" data-cta="${file}">${logo} <span data-name="${name}">Get ${name} preview</span></a>`).join("")}</div>
    <p class="release-note">Diffy is in preview. The first public release is still to come.</p>`
const features = [
    [CircleDot, "Issues & projects", "Create issues in batches, update sprints and blockers, and see linked pull requests under each issue.", "todos"],
    [GitPullRequest, "Code review", "Jump to your next review, comment on individual lines and track which files changed since you last looked.", "review"],
    [CirclePlay, "GitHub Actions", "Open failed jobs, read logs, approve deployments and rerun checks from the dashboard.", "actions"],
    [
        Bot,
        "Agent chat",
        "Ask Codex or Claude Code to explain a failure, draft a fix or summarize a PR. Follow parallel tasks in chat.",
        "chat-and-local-agents",
    ],
    [Container, "Docker", "Start Compose services, inspect logs, build images and see how much space your volumes use.", "docker"],
    [FileText, "Markdown notes", "Turn a thought into a checklist. Mention an issue with @, insert blocks with / and export your notes as PDF.", "notes"],
    [Command, "Commands & tabs", "Press ⌘ K or Ctrl K to find a repository, switch tabs or open a review by number.", "search-and-commands"],
    [
        Bell,
        "Inbox & alerts",
        "Choose which events deserve a sound or desktop notification. Keep an eye on changes from the system tray.",
        "dashboard-and-notification-preferences",
    ],
    [
        ChartNoAxesColumn,
        "Your workspace",
        "Explore commit activity in your profile. Customize the theme, accent color and Pip, your desktop companion.",
        "appearance",
    ],
]
const steps = [
    [
        CircleDot,
        "Pick an issue",
        "Start from an assigned issue. Choose Build to give your coding agent a separate Git worktree.",
        `<b>${icon(CircleDot)} orbit / web  #241</b><h3>Redesign project settings</h3><p>Separate Members and Permissions so either view can be bookmarked.</p><button class="mini" data-next>${icon(Bot)} Build</button>`,
    ],
    [
        GitBranch,
        "Watch the agent work",
        "Follow the changes in chat, answer questions and open a local preview while your own checkout stays put.",
        `<b>${icon(Bot)} Agent · orbit / web</b><p>${icon(Check)} Created isolated worktree</p><p>${icon(Check)} Added two settings routes</p><p>${icon(Check)} Navigation tests passed</p>`,
    ],
    [
        GitPullRequest,
        "Review the diff",
        "Inspect each file before you commit and push. Open a draft or request feedback from your team.",
        `<b>${icon(FileText)} settings.tsx</b><pre>  &lt;SettingsLayout&gt;
<del>-   &lt;Team /&gt;</del><ins>+   &lt;Members /&gt;
+   &lt;Permissions /&gt;</ins>  &lt;/SettingsLayout&gt;</pre>`,
    ],
    [
        GitMerge,
        "Merge with confidence",
        "Check feedback, spot conflicts and follow CI through the last job. Merge when the pull request is ready.",
        `<b>${icon(GitMerge)} Pull request #252</b><h3>Update settings navigation</h3><p>${icon(Check)} All checks passed</p><p>${icon(Check)} Approved · Merged into main</p>`,
    ],
]
const faq = [
    [
        "Do I need a Diffy account?",
        "No. Diffy uses your active GitHub CLI account. If you haven’t signed in yet, follow the device code prompt when you open Diffy.",
    ],
    [
        "Can I use Diffy without AI?",
        "Yes. The GitHub dashboard, reviews, Actions, notes and Docker work independently. To use agents, connect a supported CLI. Selected context is sent to your configured provider when you use AI features.",
    ],
    [
        "What stays on my computer?",
        "Diffy stores notes, chat history and preferences locally. Notes and chat history are unencrypted. GitHub changes sync with GitHub. On Windows, optional German voice dictation runs locally with Whisper.",
    ],
    [
        "Which systems are supported?",
        "The desktop installers target Apple silicon Macs and x64 Windows PCs. The macOS version requires a separate GitHub CLI installation.",
    ],
    ["Who’s the little character?", "That’s Pip. Click Pip to make it jump. Look out for the hard hat and coffee cup as you scroll."],
]
function home() {
    return `<section class="hero"><h1>GitHub, in focus<span>.</span></h1>
    <p>See which pull requests need you, why CI failed,<br> and what your agents are building. In one native app.</p>${buttons}</section>
    ${preview()}
    ${featureSection(features, guide)}
    <section class="block" id="workflow"><div class="story"><h2>From issue to merge<span>.</span></h2><div class="flow">
    <div>${steps.map(([glyph, title, text], i) => `<button data-step="${i}">${icon(glyph)}<span>${title}<span>${text}</span></span>${icon(ChevronRight)}</button>`).join("")}</div>
    <div class="stage"><div class="scene" aria-live="polite"></div><div class="timeline" aria-hidden="true">${steps.map(() => "<i></i>").join("")}</div></div></div></div></section>
    ${agentSection()}
    ${privacySection(guide)}
    ${featureSection(features, guide, true)}
    <section class="block" id="faq"><h2>Questions<span>?</span></h2>${faq.map(([q, a]) => `<details><summary>${q}${icon(Plus)}</summary><p>${a}</p></details>`).join("")}</section>
    <section class="end"><h2>Get Diffy<span>.</span></h2><div class="constellation"><canvas aria-hidden="true"></canvas>${pip("coffee")}</div>${buttons}</section>`
}
function downloads() {
    const requested = new URLSearchParams(location.search).get("os")
    const platform = navigator.userAgentData?.platform || navigator.platform
    const detected = /^Win/.test(platform) ? "windows" : /^Mac/.test(platform) && !navigator.maxTouchPoints ? "mac" : null
    const selected = systems.some(([id]) => id === requested) ? requested : detected
    return `<section class="hero"><h1>Download Diffy<span>.</span></h1><p role="status">Checking GitHub Releases…</p></section>
    <section class="systems">${systems
        .map(
            ([
                id,
                name,
                logo,
                arch,
                file,
                help,
            ]) => `<article data-os="${id}" class="${selected === id ? "selected" : ""}"><div class="platform-art">${logo}</div>
            <h3>${name}</h3><small>${arch} <span>.${file.split(".").pop()}</span></small><p>${help}</p>
    <a class="btn" data-file="${file}" href="${repo}/releases">View releases ${icon(ArrowUpRight)}</a></article>`
        )
        .join("")}</section>
    <div class="install">After installation, open Diffy and sign in with GitHub.<br><a href="${guide}#build-from-source">Build from source ${icon(ArrowUpRight)}</a></div>`
}

// Resolves to null while the repository has no public release.
async function latestRelease() {
    const response = await fetch("https://api.github.com/repos/mvriu5/gitboard/releases/latest", { signal: AbortSignal.timeout(6000) })
    if (response.status === 404) return null
    if (!response.ok) throw Error()
    const { assets, tag_name } = await response.json()
    return { tag: tag_name, files: assets.filter((a) => a.state === "uploaded").map((a) => a.name) }
}
async function labelButtons() {
    const release = await latestRelease().catch(() => null)
    if (!release) return
    let found = 0
    for (const button of document.querySelectorAll("[data-cta]")) {
        if (!release.files.includes(button.dataset.cta)) continue
        const label = button.querySelector("span")
        label.textContent = "Download for " + label.dataset.name
        found++
    }
    if (found) document.querySelectorAll(".release-note").forEach((note) => note.remove())
}
function offerPreviews(status) {
    status.textContent = "There’s no public release yet. You can try the latest preview build."
    for (const button of document.querySelectorAll("[data-file]")) {
        const card = button.closest("article")
        const artifact = "Installer-" + (card.dataset.os === "mac" ? "macOS" : "Windows")
        button.href = builds
        button.innerHTML = "Get preview build " + icon(ArrowUpRight)
        card.querySelector("p").insertAdjacentHTML(
            "afterend",
            `<p class="preview-steps">Sign in to GitHub, open the latest run and download <code>${artifact}</code> under Artifacts. Previews use a temporary signature, so your system may show a warning.</p>`
        )
    }
}
async function checkRelease() {
    const status = document.querySelector("[role=status]")
    try {
        const release = await latestRelease()
        if (!release) return offerPreviews(status)
        let found = 0
        for (const button of document.querySelectorAll("[data-file]")) {
            if (!release.files.includes(button.dataset.file)) continue
            button.href = repo + "/releases/download/" + encodeURIComponent(release.tag) + "/" + button.dataset.file
            button.innerHTML = icon(ArrowDownToLine) + " Download for " + button.closest("article").querySelector("h3").textContent
            found++
        }
        status.textContent = found === 2 ? "Latest release · " + release.tag : "Some installers are not yet available. Check GitHub Releases for builds."
    } catch {
        status.textContent = "Couldn’t check the latest build. Visit GitHub Releases to check availability."
    }
}
const main = document.querySelector("main")
mountAppearance()
const download = main.id === "download"
main.innerHTML = `<canvas class="waves" aria-hidden="true"></canvas>${header}${download ? downloads() : home()}${footer(brand, guide, repo, download)}`
mountSections()
const navigation = document.querySelector("header")
function updateHeader() {
    navigation.classList.toggle("scrolled", scrollY > 8)
}
updateHeader()
window.addEventListener("scroll", updateHeader, { passive: true })
animateWave(document.querySelector(".waves"))
mountMotion()
const menu = document.querySelector(".menu")
menu.onclick = () => menu.setAttribute("aria-expanded", document.querySelector("nav").classList.toggle("open"))
document.querySelector("nav").onclick = () => {
    if (menu.getAttribute("aria-expanded") === "true") menu.click()
}
if (download) checkRelease()
else {
    mountPreview()
    labelButtons()
    mountAgents()
    mountStory((index) => stageCard(index, steps[index][3]))
    mountFinale()
    if (location.hash) document.getElementById(location.hash.slice(1))?.scrollIntoView()
}
