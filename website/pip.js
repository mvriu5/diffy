// Match the ornaments and flip in desktop/src/native/pip/life.rs.
export function pip(mood = "idle") {
    return `<button class="pip" data-mood="${mood}" aria-label="Play with Pip" title="Pip"><span class="fur"><img alt="" src="/pip.png"><svg class="hat" viewBox="0 0 22 22" aria-hidden="true"><path fill="#ffbb27" d="M3 7V6a8 8 0 0 1 16 0v1Z"/><rect x="9" y="-3" width="4" height="9" rx="1" fill="#ffdf70"/><rect x="1" y="4" width="20" height="3" rx="1" fill="#ffcf45"/><path stroke="#b46710" d="M2 7h18"/></svg><svg class="coffee" viewBox="0 0 24 24" fill="none" stroke="#ffedcf" stroke-width="1.45" stroke-linecap="round" aria-hidden="true"><path fill="#432e24" d="M13 15h7v4q-3 4-7 0z"/><path d="M20 16q5 1 0 3"/><path class="steam" d="M16 12q-2-2 0-4"/></svg></span></button>`
}
export const reduced = matchMedia("(prefers-reduced-motion: reduce)")
export function playPip(button) {
    const moods = ["idle", "build", "coffee"]
    button.dataset.mood = moods[(moods.indexOf(button.dataset.mood) + 1) % 3]
    if (reduced.matches) return
    button
        .querySelector(".fur")
        .animate(
            {
                transform: [
                    "scale(1.1,.85)",
                    "translateY(-42%) rotate(-12deg)",
                    "translateY(-60%) rotate(200deg)",
                    "translateY(0) rotate(360deg) scale(1.12,.84)",
                    "rotate(360deg)",
                ],
            },
            { duration: 660, easing: "ease-in-out" }
        )
}

export function trackPip() {
    const trail = document.querySelector(".trail")
    if (!trail) return
    let queued = false
    function update() {
        queued = false
        const box = trail.getBoundingClientRect()
        const t = reduced.matches ? 1 : Math.max(0, Math.min(1, (innerHeight - box.top) / (innerHeight * 0.72)))
        trail.style.setProperty("--travel", t)
        trail.style.setProperty("--hop", -Math.abs(Math.sin(t * Math.PI * 4)) * 12 + "px")
        trail.querySelector(".pip").dataset.mood = t < 0.35 ? "idle" : t < 0.84 ? "build" : "coffee"
    }
    function schedule() {
        if (!queued) {
            queued = true
            requestAnimationFrame(update)
        }
    }
    new IntersectionObserver(([entry]) => {
        if (entry.isIntersecting) {
            schedule()
            window.addEventListener("scroll", schedule, { passive: true })
        } else window.removeEventListener("scroll", schedule)
    }).observe(trail)
    reduced.addEventListener("change", schedule)
}
