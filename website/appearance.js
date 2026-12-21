const root = document.documentElement
const system = matchMedia("(prefers-color-scheme: light)")
const favicon = document.querySelector('link[rel="icon"]')
const pip = new Image()
function updateIcon() {
    if (!favicon || !pip.naturalWidth) return
    const tile = document.createElement("canvas")
    tile.width = tile.height = 48
    const ctx = tile.getContext("2d")
    ctx.filter = getComputedStyle(root).getPropertyValue("--pip-color").trim()
    ctx.drawImage(pip, 0, 0, 48, 48)
    favicon.href = tile.toDataURL()
}
const choices = {
    theme: ["Dark", "White", "System"],
    color: ["Green", "Blue", "Violet", "Orange", "Yellow", "Pink"],
}

function syncScheme() {
    root.dataset.scheme = root.dataset.theme === "White" || (root.dataset.theme === "System" && system.matches) ? "light" : "dark"
    document.dispatchEvent(new Event("appearancechange"))
}

export function setAppearance(key, value) {
    if (!choices[key]?.includes(value)) return
    root.dataset[key] = value
    if (key === "color") updateIcon()
    syncScheme()
    try {
        localStorage.setItem("diffy." + key, value)
    } catch {
        // The current page still works when browser storage is disabled.
    }
}

export function mountAppearance() {
    for (const [key, values] of Object.entries(choices)) {
        let selected
        try {
            selected = localStorage.getItem("diffy." + key)
        } catch {
            // Fall back to the default palette.
        }
        root.dataset[key] = values.includes(selected) ? selected : values[0]
    }
    syncScheme()
    pip.onload = updateIcon
    pip.src = "/pip.png"
    system.addEventListener("change", syncScheme)
    window.addEventListener("pageshow", (event) => {
        if (event.persisted) syncScheme()
    })
}
