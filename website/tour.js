import { GitPullRequest, CircleX, Bot } from "lucide"
import { icon } from "./ui"
import { reduced } from "./pip"
import "./tour.css"

// Each stop names the next control in the preview and what to do with it.
const tours = [
    {
        name: "Review a pull request",
        glyph: GitPullRequest,
        page: "review248",
        stops: [
            ['[data-do="decision:248:Approve"]', "Read the diff, then choose Approve."],
            ['[data-do="approve:248"]', "Now submit your review."],
        ],
        end: "Review submitted. Your approval is in the pull request’s history.",
    },
    {
        name: "Find out why CI failed",
        glyph: CircleX,
        page: "187",
        section: "Pipeline",
        stops: [
            ['[data-do="runChat:187"]', "The failed job is already open. Take it to the chat."],
            [".composer [type=submit]", "Send the question."],
        ],
        end: "The cache kept old permissions after a role change. That’s your bug.",
    },
    {
        name: "Follow parallel agents",
        glyph: Bot,
        page: "agent",
        stops: [[".team details:not([open]) summary", "Three agents are building issue #241. Open one to see its changes."]],
        end: "Each agent works in its own worktree and lists the files it changed.",
    },
]
const intro = "This is Diffy with sample data. Click anything, or take a short tour."

export function tourBar() {
    return `<div class="tour"><p><b>Live demo</b><span role="status">${intro}</span></p>
    <div>${tours.map(({ name, glyph }, i) => `<button type="button" data-tour="${i}" aria-pressed="false">${icon(glyph)}${name}</button>`).join("")}</div></div>`
}

export function mountTour(win, open) {
    const root = win.closest(".try")
    const status = root.querySelector("[role=status]")
    const buttons = [...root.querySelectorAll("[data-tour]")]
    let tour, stop

    function finish(message) {
        tour = null
        status.textContent = message
        for (const button of buttons) button.setAttribute("aria-pressed", "false")
    }
    function point() {
        win.querySelectorAll(".guide").forEach((el) => el.classList.remove("guide"))
        if (!tour) return
        if (stop === tour.stops.length) return finish(tour.end)
        const [selector, hint] = tour.stops[stop]
        const target = win.querySelector(selector)
        // The visitor went somewhere else, so let them explore.
        if (!target) return finish(intro)
        status.textContent = hint
        target.classList.add("guide")
        const pane = target.closest(".screen")
        const overflow = target.getBoundingClientRect().bottom + 24 - pane.getBoundingClientRect().bottom
        if (overflow > 0) pane.scrollTop += overflow
    }
    buttons.forEach((button, i) => {
        button.onclick = () => {
            tour = tours[i]
            stop = 0
            for (const other of buttons) other.setAttribute("aria-pressed", String(other === button))
            open(tour.page, tour.section)
            point()
            root.scrollIntoView({ behavior: reduced.matches ? "instant" : "smooth" })
        }
    })
    win.addEventListener("click", (event) => {
        if (!tour) return
        if (event.target.closest(tour.stops[stop][0])) stop++
        // A submit button updates the preview after its click event.
        setTimeout(point)
    })
}
