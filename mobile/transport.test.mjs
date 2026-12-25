import test from "node:test"
import assert from "node:assert/strict"
import { invite, encode, decode } from "./transport.ts"
const key = "01".repeat(32)
test("pairing accepts only local IPv4 invitations", () => {
    assert.equal(invite("gb1|192.168.10.2|" + key).host, "192.168.10.2")
    for (const host of ["example.com", "127.0.0.1", "10.0.0.500", "8.8.8.8", "172.32.1.1", "192.168.1.1:80"])
        assert.throws(() => invite("gb1|" + host + "|" + key))
    assert.throws(() => invite("gb1|10.0.0.1|abcd"))
})
test("authenticated responses reject modifications and mismatched requests", () => {
    const packet = encode(key, new Uint8Array(24), { id: "one", data: { ok: true } })
    assert.deepEqual(decode(key, "one", packet), { ok: true })
    assert.throws(() => decode(key, "two", packet))
    assert.throws(() => decode(key, "one", packet.slice(0, -1) + (packet.endsWith("0") ? "1" : "0")))
})
