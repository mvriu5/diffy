import { reduced } from "./pip"

const clamp = (value) => Math.max(0, Math.min(1, value))

// Treat the whole scroll range as a single shot. Never capture wheel or touch events.
export function mountStory(render) {
    const section = document.querySelector("#workflow")
    const story = section.querySelector(".story")
    const scene = story.querySelector(".scene")
    const buttons = [...story.querySelectorAll("[data-step]")]
    const segments = story.querySelectorAll(".timeline i")
    let active = -1,
        queued = false
    function show(index) {
        if (active === index) return
        active = index
        buttons.forEach((button, i) => button.setAttribute("aria-pressed", String(i === index)))
        story.dataset.shot = index
        scene.innerHTML = render(index)
        if (index === 3) celebrate(scene.querySelector(".pip"))
    }
    function measure() {
        const distance = section.offsetHeight - story.offsetHeight
        const offset = parseFloat(getComputedStyle(story).top) || 0
        const start = section.getBoundingClientRect().top - offset
        return { distance, start }
    }
    function progress(value) {
        const position = value * buttons.length
        const index = Math.min(buttons.length - 1, Math.floor(position))
        show(index)
        story.style.setProperty("--zoom", Math.sin((position - index) * Math.PI).toFixed(3))
        segments.forEach((segment, i) => segment.style.setProperty("--fill", clamp(position - i)))
    }
    function update() {
        queued = false
        const { distance, start } = measure()
        if (!distance || reduced.matches) {
            story.style.removeProperty("--zoom")
            return
        }
        if (start > innerHeight || start < -distance - innerHeight) return
        progress(clamp(-start / distance))
    }
    function schedule() {
        if (!queued) requestAnimationFrame(update)
        queued = true
    }
    buttons.forEach((button, index) => {
        button.onclick = () => {
            const { distance, start } = measure()
            if (!distance || reduced.matches) return show(index)
            const target = (index + 0.48) / buttons.length
            window.scrollBy({ top: start + distance * target, behavior: "instant" })
            progress(target)
        }
    })
    show(0)
    window.addEventListener("scroll", schedule, { passive: true })
    new ResizeObserver(schedule).observe(section)
    reduced.addEventListener("change", schedule)
}

function celebrate(pip) {
    if (!pip || reduced.matches) return
    pip.animate(
        [
            { translate: "0 0" },
            { translate: "0 -38%", rotate: "-12deg", offset: 0.4 },
            { translate: "0 0", rotate: "6deg", offset: 0.74 },
            { translate: "0 0", rotate: "0deg" },
        ],
        { duration: 610, easing: "ease-in-out" }
    )
    for (let i = 0; i < 10; i++) {
        const fleck = document.createElement("i")
        fleck.className = "spark"
        pip.append(fleck)
        const theta = Math.PI * (1.08 + (0.84 * i) / 9)
        const r = 35 + 15 * (i % 3)
        fleck.animate(
            [
                { opacity: 0 },
                { opacity: 1, offset: 0.25 },
                { opacity: 0, translate: Math.cos(theta) * r + "px " + Math.sin(theta) * r + "px", rotate: "160deg" },
            ],
            { duration: 720, delay: i * 12, easing: "ease-out" }
        ).onfinish = () => fleck.remove()
    }
}

export function mountMotion() {
    const main = document.querySelector("main")
    const fine = matchMedia("(hover:hover) and (pointer:fine)")
    const buttons = document.querySelectorAll(".btn,.get,.to-top")
    for (const button of buttons) {
        button.addEventListener("pointermove", (event) => {
            if (reduced.matches || !fine.matches) return
            const box = button.getBoundingClientRect()
            const x = event.clientX - box.left,
                y = event.clientY - box.top
            button.style.setProperty("--shine", x + "px " + y + "px")
            button.style.translate = (x - box.width / 2) * 0.055 + "px " + (y - box.height / 2) * 0.13 + "px"
        })
        button.addEventListener("pointerleave", () => button.style.removeProperty("translate"))
    }
    let sleep,
        queued = false,
        x,
        y
    function wake() {
        main.classList.remove("sleeping")
        clearTimeout(sleep)
        if (!reduced.matches) sleep = setTimeout(() => main.classList.add("sleeping"), 18000)
    }
    wake()
    for (const type of ["keydown", "scroll", "pointerdown"]) window.addEventListener(type, wake, { passive: true })
    reduced.addEventListener("change", wake)
    document.addEventListener("pointermove", (event) => {
        if (reduced.matches || !fine.matches) return
        wake()
        x = event.clientX
        y = event.clientY
        if (queued) return
        queued = true
        requestAnimationFrame(() => {
            queued = false
            for (const pip of main.querySelectorAll(".pip,.brand img")) {
                const rect = pip.getBoundingClientRect()
                if (!rect.width || rect.top > innerHeight || rect.bottom < 0) continue
                const dx = x - rect.left - rect.width / 2,
                    dy = y - rect.top - rect.height / 2
                const reach = Math.max(120, Math.hypot(dx, dy))
                pip.style.setProperty("--look", (dx / reach) * 8 + "deg")
                pip.style.setProperty("--nod", (dy / reach) * 5 + "%")
            }
        })
    })
    document.addEventListener("click", (event) => {
        if (event.target.closest(".pip")) celebrate(event.target.closest(".pip"))
        if (event.target.closest("[data-example]")) requestAnimationFrame(() => celebrate(main.querySelector(".conversation .pip")))
    })
}

// Sample Geist once per layout, then draw only the moving points during assembly.
export async function mountFinale() {
    const holder = document.querySelector(".constellation")
    const canvas = holder.querySelector("canvas")
    const ctx = canvas.getContext("2d")
    await document.fonts.ready
    let particles = [],
        width,
        height,
        visible = false,
        frame,
        start,
        finished = false,
        ink
    function palette() {
        ink = getComputedStyle(holder).color
        if (finished || reduced.matches) paint(1)
    }
    function layout() {
        width = holder.clientWidth
        height = holder.clientHeight
        const dpr = width < 600 ? 2 : Math.min(2, devicePixelRatio)
        canvas.width = width * dpr
        canvas.height = height * dpr
        ctx.setTransform(dpr, 0, 0, dpr, 0, 0)
        const mask = document.createElement("canvas")
        mask.width = width
        mask.height = height
        const brush = mask.getContext("2d", { willReadFrequently: true })
        const size = width * 0.343
        brush.font = "700 " + size + "px Geist, sans-serif"
        brush.letterSpacing = -size * 0.039 + "px"
        const length = brush.measureText("Diffy.").width
        const left = (width - length - size * 0.039) / 2,
            baseline = height * 0.72
        brush.fillText("Diffy.", left, baseline)
        const pixels = brush.getImageData(0, 0, width, height).data
        const spacing = Math.max(2, Math.round(width / 205))
        particles = []
        let last = 0
        for (let y = 0; y < height; y += spacing) {
            for (let x = 0; x < width; x += spacing) {
                if (pixels[(y * width + x) * 4 + 3] < 100) continue
                last = Math.max(last, x)
                particles.push({
                    x,
                    y,
                    dx: (Math.random() - 0.5) * width,
                    dy: (Math.random() - 0.5) * height * 1.55,
                    delay: (0.23 * x) / width + Math.random() * 0.21,
                    r: spacing * (0.25 + 0.19 * Math.random()),
                })
            }
        }
        holder.style.setProperty("--landing", last - size * 0.051 + "px")
        holder.style.setProperty("--baseline", baseline - size * 0.13 + "px")
        palette()
        if (visible && !finished) run()
    }
    function paint(t) {
        ctx.clearRect(0, 0, width, height)
        ctx.fillStyle = ink
        for (const p of particles) {
            const f = clamp((t - p.delay) / 0.56)
            const remaining = (1 - f) ** 3
            ctx.globalAlpha = 0.12 + 0.88 * f
            const x = p.x + p.dx * remaining
            const y = p.y + p.dy * remaining + Math.sin(f * Math.PI * 2) * remaining * height * 0.28
            ctx.beginPath()
            ctx.arc(x, y, p.r * (0.45 + 0.55 * f), 0, Math.PI * 2)
            ctx.fill()
        }
        ctx.globalAlpha = 1
    }
    function tick(now) {
        start ??= now
        const t = clamp((now - start) / 1780)
        paint(t)
        if (t < 1) frame = requestAnimationFrame(tick)
        else finished = true
    }
    function run() {
        cancelAnimationFrame(frame)
        if (reduced.matches || finished) {
            paint(1)
            holder.classList.add("landed")
        } else if (visible) {
            holder.classList.add("landed")
            frame = requestAnimationFrame(tick)
        }
    }
    new ResizeObserver(layout).observe(holder)
    new IntersectionObserver(
        ([entry]) => {
            visible = entry.isIntersecting
            run()
        },
        { threshold: 0.24 }
    ).observe(holder)
    reduced.addEventListener("change", run)
    document.addEventListener("appearancechange", palette)
}
