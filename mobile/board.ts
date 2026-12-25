export type Item = { repo: string; number: number; title: string; pr: boolean; review: boolean; status: string; color: string; ci: string; url: string }
export type Chat = { id: string; title: string; model: string; busy: boolean }
export type Board = { items: Item[]; chats: Chat[]; accent: string; light: string; dark: string; write: boolean }
export const empty: Board = { items: [], chats: [], accent: "#238636", light: "#3fb950", dark: "#142718", write: false }
function item(repo: string, number: number, title: string, pr = false, review = false, ci = ""): Item {
    return {
        repo,
        number,
        title,
        pr,
        review,
        ci,
        url: "https://github.com/" + repo + (pr ? "/pull/" : "/issues/") + number,
        status: pr ? "In review" : number === 241 ? "In progress" : "Todo",
        color: pr ? "#b394ff" : number === 241 ? "#d29922" : "#65aaff",
    }
}
export const sample: Board = {
    ...empty,
    items: [
        item("atlas/maps", 253, "Improve contrast on night maps", true, true, "SUCCESS"),
        item("atlas/mobile", 191, "Add a compass to the trail view", true, true, "SUCCESS"),
        item("atlas/maps", 241, "Make saved routes available offline"),
        item("atlas/maps", 248, "Cache map tiles for saved routes", true, false, "SUCCESS"),
        item("atlas/maps", 236, "Add elevation labels to the route profile"),
        item("atlas/mobile", 187, "Fix location access after app resume", true, false, "FAILURE"),
        item("atlas/mobile", 182, "Show distance in miles or kilometers"),
        item("atlas/mobile", 175, "Sync trail bookmarks across devices", true, false, "PENDING"),
    ],
    chats: [{ id: "1", title: "Offline routes", model: "Codex", busy: false }],
}
