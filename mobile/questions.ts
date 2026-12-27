// An inline desktop decision is only a shortcut for composing a text message.
// Never interpret a tool request, URL or arbitrary action as a mobile command.
type Snapshot = {
    thread: string
    model: string
    busy: boolean
    partial: string
    notice: string
    turns: { user: boolean; text: string }[]
}
export type Question = {
    before: string
    text: string
    options: { label: string; reply: string }[]
}
function visible(value: unknown): value is string {
    return typeof value === "string" && !!value.trim() && value.length <= 512 && !/[\x00-\x1f\x7f\u202a-\u202e\u2066-\u2069]/.test(value)
}

export function lastQuestion(chat?: Snapshot): Question | undefined {
    if (!chat || chat.busy || chat.partial || chat.notice) return
    const turn = chat.turns.at(-1)
    if (!turn || turn.user) return
    // Only a complete, trailing inline block containing a single question.
    // Leave other widgets and malformed blocks in the transcript as plain text.
    const lines = turn.text.trimEnd().split(/\r?\n/)
    const [fence, header, body, close] = lines.slice(-4)
    if ((fence !== "```gitboard" && fence !== "```diffy") || close !== "```" || header.length > 2048 || body.length > 16000) return
    try {
        const page = JSON.parse(header)
        const card = JSON.parse(body)
        if (page.target !== "inline" || !visible(page.id) || !visible(card.text)) return
        const text: string = card.text
        const before = lines.slice(0, -4).join("\n").trimEnd()
        if (card.type === "approval") {
            return {
                before,
                text,
                options: [
                    { label: "Approve", reply: "Approved — " + text },
                    { label: "Decline", reply: "Declined — " + text },
                ],
            }
        }
        const choices = card.type === "ask" ? card.options : card.type === "choicecards" ? card.items : undefined
        if (!Array.isArray(choices) || !choices.length || choices.length > 12) return
        const options = []
        for (const choice of choices) {
            const value = card.type === "ask" ? choice : choice.label
            if (!visible(value)) return
            let label = value
            if (card.type === "choicecards" && choice.description) {
                if (!visible(choice.description)) return
                label += " — " + choice.description
            }
            options.push({ label, reply: text + " — " + value })
        }
        return { before, text, options }
    } catch {
        return
    }
}

export function sameQuestion(original: Snapshot, current?: Snapshot) {
    return !!current && !!lastQuestion(current) && !!lastQuestion(original) && original.thread === current.thread &&
        original.model === current.model && original.turns.length === current.turns.length &&
        original.turns.at(-1)?.text === current.turns.at(-1)?.text
}
