import { getRandomBytes } from "expo-crypto"
import { bytesToHex } from "@noble/ciphers/utils.js"
import * as SecureStore from "expo-secure-store"
import { Device, encode, decode, invite } from "./transport"
import { useEffect, useState, useRef } from "react"
import { AppState, Platform } from "react-native"
import { Board, empty, sample } from "./board"
export const preview = Platform.OS === "web"
const storage = "gitboard.phone.v1"
const random = (size: number) => bytesToHex(getRandomBytes(size))
type Pending = Device & { ticket?: string; expires?: number }
function request<T>(device: Device, command: object, update?: (value: Partial<T>) => void) {
    return new Promise<T>((resolve, reject) => {
        const ws = new WebSocket("ws://" + device.host + ":47831/v1")
        const id = random(24)
        let sent = false,
            seq = 0
        function fail() {
            reject(Error("Connection interrupted. Check Gitboard on your computer."))
            clearTimeout(timer)
            ws.close()
        }
        const timer = setTimeout(fail, 25000)
        ws.onerror = fail
        ws.onclose = () => {
            clearTimeout(timer)
            reject(Error("Desktop unavailable. Check your Wi-Fi and mobile access."))
        }
        ws.onmessage = ({ data }) => {
            try {
                if (!sent) {
                    if (!/^[a-f0-9]{48}$/.test(data)) return fail()
                    sent = true
                    ws.send(encode(device.key, getRandomBytes(24), { ...command, challenge: data, id }))
                    return
                }
                const reply = decode(device.key, seq ? id + "." + seq : id, data)
                if (update && reply.more && seq < 10) {
                    seq++
                    update(reply)
                    return
                }
                clearTimeout(timer)
                ws.onmessage = null
                ws.close()
                if (reply.error) reject(Error(reply.error))
                else resolve(reply)
            } catch {
                fail()
            }
        }
    })
}
export type Conversation = {
    thread: string
    title: string
    turns: { user: boolean; text: string }[]
    partial: string
    busy: boolean
    revision?: string
    branch?: string
    diff: string
    notice: string
    model: string
}
const example: Conversation = {
    thread: "1",
    title: "Offline routes",
    turns: [
        { user: true, text: "Make saved routes available offline. Keep the existing map controls." },
        { user: false, text: "I found the route cache in src/maps. It stores coordinates, but the map still fetches tiles on every launch." },
        { user: true, text: "Cache only the tiles along the route." },
        {
            user: false,
            text: "Saved routes now include a narrow strip of map tiles. Removing a route frees its tiles unless another route still uses them.\n\nAll 12 route tests passed, including the offline launch case.",
        },
    ],
    partial: "",
    busy: false,
    diff: "@@ route.ts @@\n- await save(route)\n+ await cacheTiles(route)\n+ await save(route)",
    notice: "",
    model: "Codex",
}
export function useLink(thread: string) {
    const [device, setDevice] = useState<Pending>()
    const [board, setBoard] = useState<Board>(preview ? sample : empty)
    const [chat, setChat] = useState<Conversation>()
    const [status, setStatus] = useState(preview ? "Preview" : "")
    const [active, setActive] = useState(true)
    const generation = useRef(0)
    useEffect(() => {
        if (preview) return
        let live = true
        SecureStore.getItemAsync(storage)
            .then((v) => {
                if (v && live && !generation.current) setDevice(JSON.parse(v))
            })
            .catch(() => setStatus("Unable to read Keychain."))
        const sub = AppState.addEventListener("change", (s) => setActive(s === "active"))
        return () => {
            live = false
            sub.remove()
        }
    }, [])
    useEffect(() => {
        if (preview) {
            setChat(thread ? example : undefined)
            return
        }
        if (!device || !active) return
        let live = true
        let timer: ReturnType<typeof setTimeout>
        async function poll(d: Pending) {
            let delay = thread ? 1200 : 5000
            try {
                if (d.ticket) {
                    if (Date.now() > (d.expires ?? 0)) {
                        setStatus("Code expired. Pair again.")
                        return
                    }
                    try {
                        await request({ host: d.host, key: d.ticket }, { cmd: "pair", key: d.key })
                    } catch {
                        // Approval rotates the invitation key. Prove possession of the saved device key.
                        const paired = { host: d.host, key: d.key }
                        const result = await request<Board>(paired, { cmd: "board" })
                        if (!live) return
                        await SecureStore.setItemAsync(storage, JSON.stringify(paired), { keychainAccessible: SecureStore.WHEN_UNLOCKED_THIS_DEVICE_ONLY })
                        if (!live) return
                        setDevice(paired)
                        setBoard(result)
                        setStatus("Connected")
                        return
                    }
                    delay = 1100
                } else {
                    const result = await request<Board>(d, { cmd: "board" })
                    if (!live) return
                    setBoard(result)
                    setStatus("Connected")
                    if (thread) {
                        const next = await request<Conversation>(d, { cmd: "chat", thread, stream: true }, (value) => {
                            if (!live) return
                            setChat((old) => (value.thread === thread ? (value as Conversation) : old?.thread === thread ? { ...old, ...value } : old))
                        })
                        if (live) setChat(next)
                    }
                }
            } catch (e) {
                delay = 3000
                if (live) setStatus((e as Error).message)
            }
            if (live) timer = setTimeout(() => poll(d), delay)
        }
        poll(device)
        return () => {
            live = false
            clearTimeout(timer)
        }
    }, [device, thread, active])
    function scan(raw: string) {
        const d = invite(raw)
        generation.current++
        setDevice({ host: d.host, ticket: d.key, key: random(32), expires: Date.now() + 120000 })
        setStatus("Approve this code on your computer.")
    }
    async function forget() {
        generation.current++
        setDevice(undefined)
        setBoard(empty)
        setChat(undefined)
        setStatus("")
        if (!preview) await SecureStore.deleteItemAsync(storage)
    }
    function call<T>(command: object) {
        if (!device || device.ticket || status !== "Connected") throw Error("Connect to your desktop first.")
        return request<T>(device, command)
    }
    return { board, scan, forget, call, device, status, chat: chat?.thread === thread ? chat : undefined, setBoard, setChat }
}
