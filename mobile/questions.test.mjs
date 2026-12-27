import test from "node:test"
import assert from "node:assert/strict"
import { lastQuestion, sameQuestion } from "./questions.ts"

function snapshot(card, format = "gitboard") {
    const text = ["Findings", "```" + format, '{"id":"q","target":"inline"}', JSON.stringify(card), "```"].join("\n")
    return { thread: "1", model: "Codex", busy: false, partial: "", notice: "", turns: [{ user: false, text }] }
}
const ask = { type: "ask", text: "Which one?", options: ["Small", "Large"] }
test("finished cards draft only visible text replies", () => {
    const question = lastQuestion(snapshot(ask))
    assert.equal(question.before, "Findings")
    assert.equal(question.options[1].reply, "Which one? — Large")
    const approval = lastQuestion(snapshot({ type: "approval", text: "Run tests?" }, "diffy"))
    assert.equal(approval.options[1].reply, "Declined — Run tests?")
    const choice = lastQuestion(snapshot({ type: "choicecards", text: "Pick", items: [{ label: "A", description: "Fast" }] }))
    assert.deepEqual(choice.options, [{ label: "A — Fast", reply: "Pick — A" }])
})
test("reject malformed, hidden, incomplete, user-supplied and executable options", () => {
    const chat = snapshot(ask)
    const turn = chat.turns[0]
    for (const input of [
        snapshot(ask, "json"),
        snapshot({ ...ask, options: ["A\nB"] }),
        snapshot({ ...ask, options: ["\u202eABC"] }),
        snapshot({ ...ask, options: Array(13).fill("A") }),
        snapshot({ ...ask, type: "actions" }),
        snapshot({ ...ask, options: [{ cmd: "send" }] }),
        { ...chat, turns: [{ ...turn, user: true }] },
        { ...chat, turns: [{ ...turn, text: turn.text.slice(0, -1) }] },
        { ...chat, turns: [{ ...turn, text: turn.text + "\nContinue" }] },
        { ...chat, turns: [{ ...turn, text: turn.text.replace("inline", "preview") }] },
    ]) assert.equal(lastQuestion(input), undefined)
})
test("a draft is stale if work resumes or a different answer arrives", () => {
    const chat = snapshot(ask)
    assert.equal(sameQuestion(chat, snapshot(ask)), true)
    for (const change of [{ busy: true }, { notice: "Failed" }, { partial: "..." }, { thread: "2" }, { model: "Claude" }, { turns: [] }])
        assert.equal(sameQuestion(chat, { ...chat, ...change }), false)
    assert.equal(sameQuestion(chat, snapshot({ ...ask, options: ["Other"] })), false)
})
