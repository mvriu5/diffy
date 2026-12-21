// Filled paths from desktop/src/native/sidebar.rs
export const glyphs = {
    home: "M2 10.1 10.7 2.8a2 2 0 0 1 2.6 0L22 10.1a1.2 1.2 0 0 1-.8 2.1H20v7.3a2 2 0 0 1-2 2h-4V15a1 1 0 0 0-1-1h-2a1 1 0 0 0-1 1v6.5H6a2 2 0 0 1-2-2v-7.3H2.8a1.2 1.2 0 0 1-.8-2.1Z",
    chat: "M5 3h14a3 3 0 0 1 3 3v10a3 3 0 0 1-3 3h-8l-5 4v-4H5a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3Z M6 8v2h12V8Z M6 12v2h8v-2Z",
    notes: "M5 2h10l5 5v13a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2Zm9 2v5h5ZM7 11v2h9v-2Zm0 4v2h7v-2Z",
    notifications:
        "M12 1a2 2 0 0 1 2 2v.35A7 7 0 0 1 19 10v3.2l2.1 3.2A1.35 1.35 0 0 1 20 18.5H4a1.35 1.35 0 0 1-1.1-2.1L5 13.2V10a7 7 0 0 1 5-6.65V3a2 2 0 0 1 2-2ZM9 20a3 3 0 0 0 6 0Z",
    docker: "M2 9h4v4H2zm5 0h4v4H7zm5 0h4v4h-4zM7 4h4v4H7zm5 0h4v4h-4zM1 14h16c2 0 2-2 2-4 2 .3 3 1.6 3 3h2c-.7 2-2 3-4 3-2 4-6 6-11 6-4 0-7-3-8-8Z",
    actions: "M12 1.5a10.5 10.5 0 1 0 0 21 10.5 10.5 0 1 0 0-21Z M9.5 7v10l8-5Z",
    settings:
        "M9.6 1.5h4.8l.7 2.7 2.2 1.3 2.7-.7 2.4 4.1-2 2v2.2l2 2-2.4 4.1-2.7-.7-2.2 1.3-.7 2.7H9.6l-.7-2.7-2.2-1.3-2.7.7-2.4-4.1 2-2v-2.2l-2-2L4 4.8l2.7.7 2.2-1.3Z M12 8a4 4 0 1 0 0 8 4 4 0 1 0 0-8Z",
}
// Native 16 px symbols from desktop/src/native/main.rs
const symbols = {
    note: '<path d="M3 1.5h7l3 3v10H3ZM9.5 2v3h3M6 8h4M6 11h3"/>',
    discussion: '<path d="M2.5 3.5h8v6h-5l-3 2.5Z M10.5 6h3v6l-2-1.5h-4.5"/>',
    "review-tab": '<path d="M3 2h10q1.5 0 1.5 1.5v7Q14.5 12 13 12H7l-3.5 2.5V12H3q-1.5 0-1.5-1.5v-7Q1.5 2 3 2Z M6 5 4 7l2 2 M10 5l2 2-2 2"/>',
    repo: '<rect x="2.5" y="1.5" width="11" height="13" rx="1.5"/><path d="M5.5 2v12M8 5h3"/>',
    issue: '<circle cx="8" cy="8" r="6.25"/><circle cx="8" cy="8" r="1" fill="currentColor"/>',
    pr: '<circle cx="4" cy="3" r="1.7"/><circle cx="4" cy="13" r="1.7"/><circle cx="12" cy="13" r="1.7"/><path d="M4 5v6M12 11V6q0-3-3-3H8m2-2L8 3l2 2"/>',
    right: '<path d="m6 4 4 4-4 4"/>',
    left: '<path d="m10 4-4 4 4 4"/>',
    close: '<path d="M4 4l8 8m0-8-8 8"/>',
}
export function symbol(name) {
    return `<svg class="symbol ${name}" viewBox="0 0 16 16" stroke="currentColor" stroke-width="1.35" fill="none" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${symbols[name]}</svg>`
}

// Same split tracks, colors, and marks as settings.rs. No provider connection.
const usage = { Codex: [67, 43], Claude: [32, 81] }
function mark(name) {
    const claude = name === "Claude"
    const path = claude
        ? 'd="M10.9 12 10 1.4 13 1 13 12Z" fill="#ed916c"'
        : 'd="M8.2 14.2V7.4a5.5 5.5 0 0 1 10.1-3M8.2 9.8l5.9-3.4" stroke="var(--ink)" stroke-width="1.85" fill="none" stroke-linecap="round"'
    const n = claude ? 12 : 6
    return `<svg width="14" height="14" viewBox="0 0 24 24" aria-hidden="true">${Array.from({ length: n }, (_, i) => `<path transform="rotate(${(360 * i) / n} 12 12)" ${path}/>`).join("")}</svg>`
}
function tint(used, base) {
    return used >= 95 ? "#f85149" : used >= 80 ? "#d29922" : base
}
function arc(left, percent, stroke) {
    function point(p) {
        const a = 0.11 + ((Math.PI - 0.22) * p) / 100
        return [12 + (left ? -1 : 1) * 9.5 * Math.sin(a), 12 + 9.5 * Math.cos(a)].join(" ")
    }
    return `<path stroke="${stroke}" stroke-width="3.2" d="M${point(0)} A9.5 9.5 0 0 ${+left} ${point(percent)}"/>`
}
export function usagePanel(name) {
    const rows = usage[name]
        .map((used, i) => {
            const cells = Array.from({ length: 100 }, (_, j) =>
                j < used ? `<i style="--d:${Math.round(19.6 * ((j % 10) + Math.floor(j / 10)) + 85 * i)}ms"></i>` : "<i></i>"
            ).join("")
            return `<span class="usage-row"><span class="cells" style="--tint:${tint(used, "var(--base)")}" aria-hidden="true">${cells}</span><span><b>${i ? "Weekly" : "5 hours"}</b><small>Resets ${i ? "Sun, 08:00" : "Fri, 17:30"}</small></span><span style="color:${tint(used, "inherit")}">${used}%<small>used</small></span></span>`
        })
        .join("")
    return `<span class="limits"><b>${mark(name)} ${name === "Codex" ? "OpenAI · Codex" : "Claude"}</b>${rows}</span>`
}
export const rings = Object.entries(usage)
    .map(
        ([name, [short, week]]) => `<button class="usage" data-do="usage:${name}" aria-label="${name} usage, 5 hours ${short}%, weekly ${week}%">
 ${mark(name)}<svg class="ring" viewBox="0 0 24 24" fill="none" aria-hidden="true">${arc(true, 100, "var(--border)")}${arc(false, 100, "var(--border)")}${arc(true, short, tint(short, "var(--accent)"))}${arc(false, week, tint(week, "var(--info)"))}</svg>
 <span class="usage-tip" role="tooltip">${usagePanel(name)}</span></button>`
    )
    .join("")
