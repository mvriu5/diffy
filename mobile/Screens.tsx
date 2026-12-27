import React, { useEffect, useState, useRef } from "react"
import { View as Box, Pressable as Tap, Text, ScrollView, TextInput, Linking, Alert, Image } from "react-native"
import { CameraView, useCameraPermissions } from "expo-camera"
import { useLink, preview, Conversation } from "./link"
import { Item } from "./board"
import { lastQuestion, sameQuestion } from "./questions"
import { T, s, Dot, Symbol16, muted, fg, surface, line } from "./ui"
type Link = ReturnType<typeof useLink>
type Props = { link: Link }
function Button({ title, onPress, color, disabled }: { title: string; onPress: () => void; color?: string; disabled?: boolean }) {
    return (
        <Tap
            accessibilityRole="button"
            disabled={disabled}
            onPress={onPress}
            style={[
                s.btn,
                {
                    backgroundColor: color || surface,
                    borderWidth: 1,
                    borderColor: color || "#333333",
                    opacity: disabled ? 0.55 : 1,
                    minHeight: 40,
                    justifyContent: "center",
                },
            ]}
        >
            <T c={color ? "white" : fg} b n={13}>
                {title}
            </T>
        </Tap>
    )
}
export function Pair({ link }: { link: Link }) {
    const { device, status, board, scan, forget } = link
    const [permission, request] = useCameraPermissions()
    const [camera, show] = useState(false)
    const [error, report] = useState("")
    const scanned = useRef(false)
    const connected = !!device && !device.ticket
    async function start() {
        if (preview) {
            report("Camera scanning is available in the iPhone app.")
            return
        }
        try {
            if (!permission?.granted && !(await request()).granted) {
                report("Allow camera access in iOS Settings.")
                return
            }
            scanned.current = false
            report("")
            show(true)
        } catch {
            report("Camera unavailable.")
        }
    }
    return (
        <ScrollView contentContainerStyle={[s.body, { paddingTop: 32 }]}>
            <Box style={{ alignItems: "center", gap: 10, paddingBottom: 16 }}>
                <Image source={require("./assets/icon.png")} style={{ height: 74, width: 74, borderRadius: 16 }} />
                <T b n={21}>
                    {connected ? "Paired computer" : device ? "Confirm pairing" : "Pair your computer"}
                </T>
                <T c={muted}>{connected ? device.host : "Connect to Gitboard over Wi-Fi"}</T>
            </Box>
            {camera ? (
                <>
                    <CameraView
                        style={{ height: 310 }}
                        facing="back"
                        barcodeScannerSettings={{ barcodeTypes: ["qr"] }}
                        onBarcodeScanned={({ data }) => {
                            if (scanned.current) return
                            scanned.current = true
                            show(false)
                            try {
                                scan(data)
                            } catch (e) {
                                report((e as Error).message)
                            }
                        }}
                    />
                    <Button title="Cancel" onPress={() => show(false)} />
                </>
            ) : device ? (
                <Box style={[s.card, s.body]}>
                    {device.ticket && (
                        <T b n={22}>
                            {device.key.slice(0, 8)}
                        </T>
                    )}
                    <T>{status}</T>
                    {connected && <T c={muted}>{board.write ? "Write access enabled" : "Read-only access"}</T>}
                    <Button
                        title={connected ? "Forget computer" : "Cancel pairing"}
                        onPress={() => forget().catch(() => report("Unable to clear Keychain."))}
                    />
                    <T n={12} c={muted}>
                        To revoke access, choose Forget saved phone on your computer.
                    </T>
                </Box>
            ) : (
                <>
                    <Box style={s.card}>
                        {[
                            "Connect both devices to the same Wi-Fi network.",
                            "Open Settings → Mobile in Gitboard on your computer and select Pair device.",
                            "Scan the QR code, then confirm the matching code on your computer.",
                        ].map((step, i) => (
                            <Box key={step} style={[s.row, s.entry, { borderTopWidth: i ? 1 : 0, gap: 12, paddingVertical: 16 }]}>
                                <Box
                                    style={{
                                        backgroundColor: board.dark,
                                        borderRadius: 14,
                                        width: 28,
                                        height: 28,
                                        alignItems: "center",
                                        justifyContent: "center",
                                    }}
                                >
                                    <T b c={board.light}>
                                        {i + 1}
                                    </T>
                                </Box>
                                <Box style={{ flex: 1 }}>
                                    <T>{step}</T>
                                </Box>
                            </Box>
                        ))}
                    </Box>
                    <Button title="Scan QR code" onPress={start} color={board.accent} />
                    <T c={muted} n={12}>
                        Your GitHub credentials stay on your computer.
                    </T>
                </>
            )}
            {!!error && <T c="#f85149">{error}</T>}
        </ScrollView>
    )
}
function Diff({ patch, onReview }: { patch: string; onReview?: () => void }) {
    const [visible, toggle] = useState(false)
    return (
        <Box style={s.card}>
            <Tap
                style={[s.row, s.entry, { borderTopWidth: 0, backgroundColor: surface }]}
                onPress={() => {
                    toggle(!visible)
                    if (!visible) onReview?.()
                }}
            >
                <Symbol16 name={visible ? "down" : "right"} />
                <T n={13} b>
                    View diff
                </T>
            </Tap>
            {visible && (
                <ScrollView horizontal>
                    <Box style={{ padding: 10 }}>
                        {patch
                            .slice(0, 24000)
                            .split("\n")
                            .map((l, i) => (
                                <Text
                                    key={i}
                                    style={{
                                        fontFamily: "Mono",
                                        fontSize: 12,
                                        lineHeight: 19,
                                        color: l.startsWith("+") ? "#59cd70" : l.startsWith("-") ? "#f97872" : muted,
                                    }}
                                >
                                    {l}
                                </Text>
                            ))}
                        {patch.length > 24000 && <T>Preview truncated</T>}
                    </Box>
                </ScrollView>
            )}
        </Box>
    )
}
function Editor({ value, set, placeholder }: { value: string; set: (v: string) => void; placeholder: string }) {
    return (
        <TextInput
            multiline
            maxLength={16000}
            style={[s.card, { padding: 12, fontFamily: "Geist", color: fg, backgroundColor: surface, minHeight: 50, maxHeight: 154 }]}
            value={value}
            onChangeText={set}
            placeholderTextColor={muted}
            placeholder={placeholder}
        />
    )
}
function confirm(title: string, action: () => void) {
    Alert.alert(title, "This action runs on your paired computer.", [
        { text: "Cancel", style: "cancel" },
        { text: "Continue", onPress: action },
    ])
}
export function Chats({ link, thread, select }: Props & { thread: string; select: (id: string) => void }) {
    const { board, chat } = link
    const [message, set] = useState("")
    const [error, report] = useState("")
    const [sending, busy] = useState(false)
    const [commit, setCommit] = useState("")
    const [reviewed, review] = useState("")
    const [answering, answer] = useState<Conversation>()
    const question = lastQuestion(chat)
    const stale = !!answering && !sameQuestion(answering, chat)
    async function push() {
        busy(true)
        report("")
        try {
            await link.call({ cmd: "commit", thread, revision: chat?.revision, message: commit })
            setCommit("")
            review("")
        } catch (e) {
            report((e as Error).message)
        } finally {
            busy(false)
        }
    }
    const scroll = useRef<React.ComponentRef<typeof ScrollView>>(null)
    async function send() {
        busy(true)
        report("")
        try {
            if (answering) {
                const current = await link.call<Conversation>({ cmd: "chat", thread })
                if (!sameQuestion(answering, current)) {
                    link.setChat(current)
                    report("Review the latest question before replying.")
                    return
                }
            }
            link.setChat(await link.call<Conversation>({ cmd: "send", thread, message }))
            answer(undefined)
            set("")
        } catch (e) {
            report((e as Error).message)
        } finally {
            busy(false)
        }
    }
    if (!thread)
        return (
            <ScrollView contentContainerStyle={s.body}>
                <Box style={s.card}>
                    {board.chats.map((c, i) => (
                        <Tap key={c.id} style={[s.row, s.entry, { borderTopWidth: i ? 1 : 0 }]} onPress={() => select(c.id)}>
                            <Dot color={c.busy ? board.light : muted} />
                            <Box style={{ flex: 1 }}>
                                <T b>{c.title}</T>
                                <T n={12} c={muted}>
                                    {c.model}
                                </T>
                            </Box>
                            <Symbol16 name="right" />
                        </Tap>
                    ))}
                </Box>
                {!board.chats.length && <T c={muted}>Open a chat on desktop or start an agent from an issue.</T>}
            </ScrollView>
        )
    return (
        <Box style={{ flex: 1 }}>
            <Tap style={[s.row, s.entry]} onPress={() => select("")}>
                <T c={board.light}>‹ Chats</T>
                <Box style={{ flex: 1 }}>
                    <T b>{chat?.title ?? "Loading…"}</T>
                </Box>
                <T c={muted} n={12}>
                    {chat?.model}
                </T>
            </Tap>
            <ScrollView ref={scroll} onContentSizeChange={() => scroll.current?.scrollToEnd()} contentContainerStyle={[s.body, { gap: 18 }]}>
                {chat?.turns.map((turn, i) => (
                    <Box key={i} style={turn.user ? [s.card, { alignSelf: "flex-end", maxWidth: "90%", backgroundColor: surface, padding: 12 }] : { gap: 6 }}>
                        {!turn.user && (
                            <T b c={muted} n={12}>
                                {chat.model || "Assistant"}
                            </T>
                        )}
                        <T>{question && i === chat.turns.length - 1 ? question.before : turn.text}</T>
                    </Box>
                ))}
                {question && (
                    <Box style={[s.card, { padding: 12, gap: 8 }]}>
                        <T b c={board.light}>Reply requested</T>
                        <T>{question.text}</T>
                        {board.write && <T c={muted} n={12}>Choose a draft, then review and send it as a chat reply.</T>}
                        {question.options.map(({ label, reply }, i) =>
                            board.write ? (
                                <Button key={i} title={label} disabled={sending || !!message || link.status !== "Connected"}
                                    onPress={() => { answer(chat); set(reply) }} />
                            ) : <T key={i} c={muted}>{label}</T>
                        )}
                    </Box>
                )}
                {!!chat?.partial && <T>{chat.partial}</T>}
                {chat?.busy && <T c={board.light}>Working…</T>}
                {!!chat?.notice && <T c={muted}>{chat.notice}</T>}
                {!!chat?.diff && <Diff key={chat.revision} patch={chat.diff} onReview={() => review(chat.revision ?? "")} />}
                {board.write && chat?.revision && reviewed === chat.revision && (
                    <Box style={{ gap: 8 }}>
                        <Editor value={commit} set={setCommit} placeholder="Commit message" />
                        <Button
                            title="Commit and Push"
                            disabled={sending || !commit.trim()}
                            onPress={() => confirm("Commit and push to " + chat.branch + "?", push)}
                        />
                    </Box>
                )}
            </ScrollView>
            <Box style={[s.body, { borderTopColor: line, borderTopWidth: 1 }]}>
                {!!error && <T c="#f85149">{error}</T>}
                {board.write ? (
                    <>
                        {stale && <T c="#d29922">The conversation changed. Clear this draft and review the latest response.</T>}
                        <Editor placeholder={question ? "Reply to the question" : "Message agent"} value={message} set={(v) => {
                            if (!v) answer(undefined)
                            set(v)
                        }} />
                        <Button
                            title="Send"
                            color={board.accent}
                            disabled={!message.trim() || sending || !chat || chat.busy || stale || link.status !== "Connected"}
                            onPress={() => confirm("Send message to agent?", send)}
                        />
                    </>
                ) : (
                    <T c={muted} n={13}>
                        Read only · Enable write access on desktop to reply.
                    </T>
                )}
            </Box>
        </Box>
    )
}
type Details = { body: string; files: { filename: string; patch?: string }[]; comments: { user: { login: string }; body: string }[] }
export function ItemScreen({ link, item, back, select }: Props & { item: Item | null; back: () => void; select: (id: string) => void }) {
    const { board, call } = link
    const [target, pick] = useState(item ?? board.items[0])
    const [info, load] = useState<Details>()
    const [message, set] = useState("")
    const [description, describe] = useState("")
    const [notice, report] = useState("")
    const [busy, lock] = useState(false)
    const [reload, refresh] = useState(0)
    useEffect(() => {
        if (!item) return
        let live = true
        if (preview) load({ body: "Preview with sample data.", comments: [], files: [] })
        else
            Promise.resolve()
                .then(() => call<Details>({ cmd: "details", url: item.url }))
                .then((x) => {
                    if (live) load(x)
                })
                .catch((e) => {
                    if (live) report(e.message)
                })
        return () => {
            live = false
        }
    }, [item, reload])
    async function act(cmd: string) {
        lock(true)
        report("")
        try {
            const result = await call<{ started?: string; created?: string }>({ cmd, url: target.url, message, description })
            if (result.started) {
                select(result.started)
                return
            }
            set("")
            describe("")
            report(result.created || "Comment posted.")
            refresh((x) => x + 1)
        } catch (e) {
            report((e as Error).message)
        } finally {
            lock(false)
        }
    }
    return (
        <ScrollView contentContainerStyle={s.body}>
            <Tap disabled={busy} onPress={back}>
                <T c={board.light}>‹ Home</T>
            </Tap>
            <T b n={18}>
                {item?.title ?? "New issue"}
            </T>
            {item ? (
                <>
                    <Tap onPress={() => Linking.openURL(item.url)}>
                        <T c={board.light}>
                            {item.repo} #{item.number} ↗
                        </T>
                    </Tap>
                    {info ? (
                        <>
                            <T>{info.body || "No description."}</T>
                            {info.files.map((f) => (
                                <Box key={f.filename} style={{ gap: 6 }}>
                                    <T b n={13}>
                                        {f.filename}
                                    </T>
                                    {f.patch ? <Diff patch={f.patch} /> : <T c={muted}>Patch unavailable</T>}
                                </Box>
                            ))}
                            {info.files.length === 100 && <T c={muted}>First 100 files shown</T>}
                            {info.comments.map((c, i) => (
                                <Box key={i} style={[s.card, s.body]}>
                                    <T c={muted} b>
                                        {c.user.login}
                                    </T>
                                    <T>{c.body}</T>
                                </Box>
                            ))}
                            {info.comments.length === 30 && <T c={muted}>First 30 comments shown</T>}
                        </>
                    ) : (
                        !notice && <T c={muted}>Loading…</T>
                    )}
                    {board.write && !item.pr && (
                        <Button disabled={busy} title="Build with agent" onPress={() => confirm("Start an agent for this issue?", () => act("build"))} />
                    )}
                </>
            ) : (
                Array.from(new Map(board.items.map((x) => [x.repo, x])).values()).map((i) => (
                    <Tap key={i.repo} onPress={() => pick(i)}>
                        <T c={target?.repo === i.repo ? board.light : muted}>{i.repo}</T>
                    </Tap>
                ))
            )}
            {!!notice && <T>{notice}</T>}
            {board.write && target ? (
                <>
                    <Editor value={message} set={set} placeholder={item ? "Leave a comment" : "Issue title"} />
                    {!item && <Editor value={description} set={describe} placeholder="Description" />}
                    <Button
                        disabled={busy || !message.trim()}
                        color={board.accent}
                        title={item ? "Comment" : "Create issue"}
                        onPress={() => confirm(item ? "Post comment?" : "Create issue in " + target.repo + "?", () => act(item ? "comment" : "create"))}
                    />
                </>
            ) : (
                <T c={muted}>{target ? "Enable write access in desktop Settings → Mobile." : "No repository on the board yet."}</T>
            )}
        </ScrollView>
    )
}

type Container = { id: string; name: string; status: string; running: boolean }
export function Docker({ link }: Props) {
    const [list, show] = useState<Container[]>([])
    const [notice, report] = useState("")
    const [busy, lock] = useState(false)
    async function load(verb?: string, container?: string) {
        lock(true)
        report("")
        try {
            const result = preview
                ? { containers: [{ id: "sample", name: "atlas-db", status: "Up 3 hours", running: true }] }
                : await link.call<{ containers: Container[] }>({ cmd: "docker", verb, container })
            show(result.containers)
            if (!result.containers.length) report("No containers.")
        } catch (e) {
            report((e as Error).message)
        } finally {
            lock(false)
        }
    }
    useEffect(() => {
        load()
    }, [])
    return (
        <ScrollView contentContainerStyle={s.body}>
            <Button title={busy ? "Loading..." : "Refresh containers"} disabled={busy} onPress={() => load()} />
            {!!notice && <T c={muted}>{notice}</T>}
            {list.map((c) => (
                <Box style={[s.card, s.body]} key={c.id}>
                    <Box style={s.row}>
                        <Dot color={c.running ? link.board.light : muted} />
                        <T b>{c.name}</T>
                    </Box>
                    <T c={muted}>{c.status}</T>
                    {link.board.write && (
                        <Box style={s.row}>
                            {(c.running ? ["Stop", "Restart"] : ["Start"]).map((v) => (
                                <Button key={v} title={v} disabled={busy} onPress={() => confirm(v + " " + c.name + "?", () => load(v.toLowerCase(), c.id))} />
                            ))}
                        </Box>
                    )}
                </Box>
            ))}
        </ScrollView>
    )
}
