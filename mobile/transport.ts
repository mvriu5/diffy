import { xchacha20poly1305 } from "@noble/ciphers/chacha.js"
import { bytesToHex as hex, hexToBytes as bytes, utf8ToBytes, bytesToUtf8 } from "@noble/ciphers/utils.js"

export type Device = { host: string; key: string }
export function invite(raw: string): Device {
    const [version, host, key, extra] = raw.split("|")
    if (version !== "gb1" || extra !== undefined || !/^([0-9]{1,3}\.){3}[0-9]{1,3}$/.test(host) || !/^[a-f0-9]{64}$/.test(key ?? ""))
        throw Error("Scan a Gitboard pairing code.")
    const [a, b, ...rest] = host.split(".").map(Number)
    if (![a, b, ...rest].every((v) => v <= 255) || !(a === 10 || (a === 192 && b === 168) || (a === 172 && b >= 16 && b <= 31)))
        throw Error("Use a private network.")
    return { host, key }
}
export function encode(key: string, nonce: Uint8Array, payload: object) {
    return hex(nonce) + hex(xchacha20poly1305(bytes(key), nonce).encrypt(utf8ToBytes(JSON.stringify(payload))))
}
export function decode(key: string, id: string, frame: string) {
    const cipher = xchacha20poly1305(bytes(key), bytes(frame.slice(0, 48)))
    const result = JSON.parse(bytesToUtf8(cipher.decrypt(bytes(frame.slice(48)))))
    if (result.id !== id || !result.data) throw Error("Invalid desktop response.")
    return result.data
}
