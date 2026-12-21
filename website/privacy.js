import { Monitor, FileText, MessagesSquare, SlidersHorizontal, Database, GitPullRequest, Bot, ArrowUpRight } from "lucide"
import { icon } from "./ui"
import "./privacy.css"

const facts = [
    ["No Diffy account", "Diffy uses your GitHub CLI sign-in. Requests go straight from your computer to GitHub, with no Diffy server in between."],
    [
        "Your work is stored locally",
        "Notes, chats and preferences are files on your computer. They aren’t encrypted, so protect your device as you would for your code.",
    ],
    [
        "AI only if you connect it",
        "Reviews, Actions and notes work without it. If you use an AI feature, the context it needs goes to the provider you chose.",
    ],
]
const stored = [
    [FileText, "Notes"],
    [MessagesSquare, "Chat history"],
    [SlidersHorizontal, "Preferences"],
    [Database, "GitHub cache"],
]
export function privacySection(guide) {
    return `<section class="block" id="privacy"><h2>Local by default<span>.</span></h2>
    <div class="privacy"><div><dl>${facts.map(([name, text]) => `<div><dt>${name}</dt><dd>${text}</dd></div>`).join("")}</dl>
    <p><a href="${guide}#desktop-for-macos-and-windows">Sign-in and local storage ${icon(ArrowUpRight)}</a><a href="${guide}#optional-ai-features">What AI features send ${icon(ArrowUpRight)}</a></p></div>
    <div class="dataflow" role="img" aria-label="Notes, chat history, preferences and the GitHub cache stay on your computer. Diffy connects directly to GitHub, and to an AI provider only if you connect one.">
    <div class="device"><b>${icon(Monitor)} Your computer</b><ul>${stored.map(([glyph, name]) => `<li>${icon(glyph)} ${name}</li>`).join("")}</ul></div>
    <div class="routes"><div><i></i><b>${icon(GitPullRequest)} GitHub</b><small>Direct connection</small></div><div class="optional"><i></i><b>${icon(Bot)} AI provider</b><small>Only if you connect one</small></div></div>
    </div></div></section>`
}
