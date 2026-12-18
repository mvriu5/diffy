import { encode, decode } from "./transport.ts"
import assert from "node:assert/strict"
const socket = new WebSocket("ws://127.0.0.1:" + process.argv[2] + "/v1")
const key = "01".repeat(32)
const timeout = setTimeout(() => process.exit(1), 9000)
let sent = false
socket.onmessage = ({ data }) => {
    if (!sent) {
        sent = true
        socket.send(encode(key, crypto.getRandomValues(new Uint8Array(24)), { id: "one", challenge: data, cmd: "board" }))
        return
    }
    assert.equal(decode(key, "one", data).title, "Grüße 🐈")
    socket.onmessage = null
    socket.close()
    clearTimeout(timeout)
}
