// Two fields of luminous points, folded around the product window.
export function animateWave(canvas) {
    const ctx = canvas.getContext("2d")
    const reduced = matchMedia("(prefers-reduced-motion: reduce)")
    let w,
        h,
        frame,
        last = 0,
        visible = false
    const stars = Array.from({ length: 400 }, () => [Math.random(), Math.random(), Math.random()])
    let ink, crestColor
    function palette() {
        const root = document.documentElement
        const style = getComputedStyle(root)
        ink = style.getPropertyValue(root.dataset.scheme === "light" ? "--base" : "--glow").trim()
        crestColor = style.getPropertyValue(root.dataset.scheme === "light" ? "--base" : "--beam").trim()
        if (w && h) draw(performance.now() / 1000)
    }
    palette()
    document.addEventListener("appearancechange", palette)
    const opening = performance.now()
    function draw(time) {
        const scatter = reduced.matches ? 0 : Math.max(0, 1 - Math.max(0, time - opening / 1000) / 1.65) ** 3
        ctx.clearRect(0, 0, w, h)
        ctx.fillStyle = ink
        for (const [x, y, a] of stars) {
            ctx.globalAlpha = a * 0.55 * (0.7 + 0.3 * Math.sin(time + x * 40))
            ctx.fillRect(x * w + (x - 0.5) * scatter * w, y * h + (y - 0.5) * scatter * h, 1 + a, 1 + a)
        }
        const edge = Math.min(w * 0.49, 880)
        for (const side of [-1, 1]) {
            // The bright crest and the particles share the same fold.
            ctx.save()
            if (side > 0) {
                ctx.translate(w, 0)
                ctx.scale(-1, 1)
            }
            const light = ctx.createLinearGradient(0, 0, edge, 0)
            light.addColorStop(0, ink)
            light.addColorStop(0.29, crestColor + "ad")
            light.addColorStop(0.74, ink + "20")
            light.addColorStop(1, ink + "00")
            ctx.strokeStyle = light
            const drift = Math.sin(time * 0.46 + side)
            const crest = h * (0.37 + 0.065 * drift + side * 0.035)
            for (let i = -24; i <= 24; i++) {
                const k = i / 24
                ctx.beginPath()
                ctx.moveTo(0, crest + k * h * 0.18)
                ctx.bezierCurveTo(edge * 0.4, crest + h * (0.27 - k * 0.25), edge * 0.45, h * (0.48 + k * 0.23 - 0.09 * drift), edge, h * 0.84)
                ctx.globalAlpha = (1 - scatter) * (w < 640 ? 0.35 : 1) * (0.025 + 0.42 * Math.exp(-Math.abs(i) / 3))
                ctx.lineWidth = i === 0 ? 1.5 : 0.75
                ctx.stroke()
                if (!i) {
                    for (const width of [7, 18, 40, 80]) {
                        ctx.globalAlpha = (w < 640 ? 0.08 : 0.26) / Math.sqrt(width)
                        ctx.lineWidth = width
                        ctx.stroke()
                    }
                }
            }
            ctx.restore()
            for (let x = 0; x < edge; x += 4) {
                const u = x / edge,
                    phase = time * 0.42 + side + u * 5
                const base = h * (0.42 + 0.47 * u + 0.105 * Math.sin(phase) + 0.08 * side * Math.cos(u * 8))
                const bend = h * (0.18 * Math.cos(phase * 0.84) + 0.08)
                for (let i = 0; i < 64; i++) {
                    const v = i / 64,
                        k = 2 * v - 1
                    const y = base + k * bend + Math.sin(k * 3 + phase) * h * 0.082
                    const a = Math.sin(v * Math.PI) * (1 - u ** 1.5)
                    ctx.globalAlpha = a * (0.38 + 0.28 * Math.sin(i * 0.22 + phase))
                    const offset = scatter ? scatter * Math.sin(i * 377 + x * 4.71) : 0
                    ctx.fillRect((side < 0 ? x : w - x) + offset * edge * 0.3, y + offset * h * 0.62, 1.45, 1.45)
                }
            }
        }
        ctx.globalAlpha = 1
    }
    function tick(t) {
        if (t - last > 32) {
            draw(t / 1000)
            last = t
        }
        frame = requestAnimationFrame(tick)
    }
    function start() {
        cancelAnimationFrame(frame)
        if (visible && !reduced.matches) frame = requestAnimationFrame(tick)
        else draw(0)
    }
    new ResizeObserver(() => {
        const scale = Math.min(devicePixelRatio, 2)
        w = canvas.clientWidth
        h = canvas.clientHeight
        canvas.width = w * scale
        canvas.height = h * scale
        ctx.setTransform(scale, 0, 0, scale, 0, 0)
        draw(0)
    }).observe(canvas)
    new IntersectionObserver(([entry]) => {
        visible = entry.isIntersecting
        start()
    }).observe(canvas)
    reduced.addEventListener("change", start)
}
