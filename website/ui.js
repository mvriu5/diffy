export function icon(paths) {
    return `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${paths
        .map(
            ([tag, attrs]) =>
                `<${tag} ${Object.entries(attrs)
                    .map(([k, v]) => `${k}="${v}"`)
                    .join(" ")}/>`
        )
        .join("")}</svg>`
}

export const escapeText = (value) => String(value).replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;")
export const act = (action, label, cls = "", title = "") =>
    `<button type="button" data-do="${action}" class="${cls}" ${title ? `title="${title}" aria-label="${title}"` : ""}>${label}</button>`
