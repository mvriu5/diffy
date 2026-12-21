import { CircleDot, GitPullRequest, GitBranch, GitMerge, Check, FileText, ArrowRight, ArrowUp, ArrowUpRight, MessagesSquare, MousePointer2 } from "lucide"
import { icon } from "./ui"
import { pip, playPip, trackPip, reduced } from "./pip"
import "./sections.css"

const demos = [
    `<div class="tree"><small>${icon(GitBranch)} orbit / web<em>Closed</em></small><div>${icon(CircleDot)} <span>#241</span> Project settings</div><div>${icon(GitPullRequest)} <span>#252</span> Navigation</div><div>${icon(GitMerge)} Merged into main<b class="demo-pointer">${icon(MousePointer2)}</b></div></div>`,
    `<div class="review"><small>${icon(FileText)} session.ts<em>Approved</em></small><pre>  const session = get()
<del>− const ttl = 0</del><ins>+ const ttl = 3600</ins>  return session</pre><div>${icon(MessagesSquare)} Looks good to me ${icon(Check)}</div></div>`,
    `<div class="ci-demo"><small>${icon(GitBranch)} main · #252<em>Passed</em></small><div>${["Lint", "Test", "Build"].map((stage) => `<span>${icon(Check)}${stage}</span>`).join("")}</div><div>${icon(Check)} All checks passed <span>1m 12s</span></div></div>`,
]
function miniature(glyph, index) {
    const effect = ["signal", "containers", "checklist", "keys", "alerts", "commits"][index]
    const count = [25, 3, 3, 2, 3, 55][index]
    const items = Array.from({ length: count }, (_, i) => {
        if (effect === "keys") return `<kbd>${i ? "K" : "⌘"}</kbd>`
        return `<i style="--i:${i};--level:${(1 + ((i * 17) % 11)) / 11}">${effect === "checklist" ? icon(Check) : ""}</i>`
    })
    return `<div class="miniature ${effect}" aria-hidden="true"><div>${icon(glyph)}</div><div>${items.join("")}</div></div>`
}
export function featureSection(features, guide, more = false) {
    const cards = (more ? features.slice(3) : features.slice(0, 3)).map(
        ([glyph, title, text, anchor], i) =>
            `<a href="${guide}#${anchor}">${more ? miniature(glyph, i) : `<div class="demo" aria-hidden="true">${demos[i]}</div>`}<h3>${title} ${icon(ArrowUpRight)}</h3><p>${text}</p></a>`
    )
    return `<section class="block" id="${more ? "more" : "features"}"><div class="feature-title"><h2>${more ? "More in Diffy" : "Inside Diffy"}<span>.</span></h2>${more ? "" : `<div class="trail"><i></i><i></i><i></i>${pip()}</div>`}</div><div class="features">${cards.join("")}</div></section>`
}

export function stageCard(step, html) {
    const status = ["In progress", "Building", "In review", "Merged"][step]
    const extra = [
        `<div class="branch">${icon(GitBranch)} main ${icon(ArrowRight)} issue-241</div>`,
        `<div class="branch">${icon(FileText)} settings.tsx <ins>+32</ins><del>−9</del></div>`,
        `<div class="branch">${icon(MessagesSquare)} 2 comments <ins>+32</ins><del>−9</del></div>`,
        `<div class="branch">${icon(GitMerge)} main · 9a7ce42 ${icon(Check)}</div>`,
    ]
    return `<div class="workflow-card"><div class="card-top">${pip(["idle", "build", "idle", "coffee"][step])}<span class="badge ${step === 0 ? "progress" : step === 3 ? "Ready" : ""}">${status}</span></div>${html}${extra[step]}</div>`
}
export function footer(brand, guide, repo, download) {
    return `<footer><div class="foot-links">
    <div class="footer-brand">${brand}<a class="credit" href="https://ahsmus.com">by @mvriu5 ${icon(ArrowUpRight)}</a></div>
    <div><b>Product</b><a href="/#features">Features</a><a href="/#workflow">Workflow</a><a href="/#privacy">Privacy</a><a href="/download/">Download</a></div>
    <div><b>Resources</b><a href="${guide}">User guide ${icon(ArrowUpRight)}</a><a href="${repo}">GitHub ${icon(ArrowUpRight)}</a><a href="${repo}/releases">Releases ${icon(ArrowUpRight)}</a></div>
    <a class="to-top" href="#" aria-label="Back to top">${icon(ArrowUp)}</a></div>
 ${download ? `<div class="wordmark" aria-hidden="true">${[..."Diffy."].map((l, i) => `<span style="--i:${i}">${l}</span>`).join("")}</div>` : ""}</footer>`
}
function accordion(details) {
    const summary = details.querySelector("summary")
    let animation
    summary.onclick = (e) => {
        if (reduced.matches) return
        e.preventDefault()
        const start = details.offsetHeight
        const opening = !details.open || details.classList.contains("closing")
        animation?.cancel()
        details.open = true
        details.classList.toggle("closing", !opening)
        const end = opening ? details.offsetHeight : summary.offsetHeight + 1
        animation = details.animate([{ height: start + "px" }, { height: end + "px" }], { duration: 320, easing: "cubic-bezier(.22,1,.36,1)" })
        animation.onfinish = () => {
            details.open = opening
            details.classList.remove("closing")
        }
    }
}
export function mountSections() {
    trackPip()
    const playback = new IntersectionObserver((entries) => {
        for (const entry of entries) entry.target.classList.toggle("playing", entry.isIntersecting)
    })
    document.querySelectorAll(".features a,.stage,.end,.frame").forEach((el) => playback.observe(el))
    document.querySelectorAll(".features a").forEach((card) => {
        card.addEventListener("pointermove", (event) => {
            if (reduced.matches || event.pointerType !== "mouse") return
            const rect = card.getBoundingClientRect()
            card.style.setProperty("--x", (event.clientX - rect.left) / rect.width)
            card.style.setProperty("--y", (event.clientY - rect.top) / rect.height)
        })
    })
    document.addEventListener("click", (e) => {
        const button = e.target.closest(".pip")
        if (button && !e.shiftKey) playPip(button)
        if (e.target.closest("[data-next]")) document.querySelector('[data-step="1"]').click()
    })
    document.querySelectorAll("#faq details").forEach(accordion)
    const observer = new IntersectionObserver(
        (entries) => {
            let delay = 0
            for (const entry of entries) {
                if (!entry.isIntersecting) continue
                const el = entry.target
                observer.unobserve(el)
                el.style.setProperty("--delay", Math.min(delay, 350) + "ms")
                el.classList.add("arrived")
                delay += 85
            }
        },
        { rootMargin: "0px 0px -3% 0px" }
    )
    document
        .querySelectorAll(
            ".block h2,.agent-copy button,.conversation,.features a,.flow [data-step],.stage,.privacy dl>div,.dataflow,#faq details,.end>*,.foot-links>*,.wordmark"
        )
        .forEach((el) => {
            el.classList.add("reveal")
            observer.observe(el)
        })
}
