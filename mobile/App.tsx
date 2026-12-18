import React, { useState } from "react"
import { View as Box, Pressable as Tap, Image, ScrollView, Platform, KeyboardAvoidingView, StatusBar } from "react-native"
import { SafeAreaProvider, SafeAreaView } from "react-native-safe-area-context"
import { useFonts } from "expo-font"
import Svg, { Path } from "react-native-svg"
import { paths } from "./icons"
import { Item, Board } from "./board"
const web = Platform.OS === "web"
import { s, T, Dot, Symbol16, fg, muted, bg, surface } from "./ui"
import { Chats, ItemScreen, Pair, Docker } from "./Screens"
import { useLink } from "./link"
const tabs = { home: "Home", chat: "Chats", docker: "Docker", settings: "Settings" }
type Tab = keyof typeof tabs
export default function App() {
    const [fonts] = useFonts({ Geist: require("./assets/Geist400.ttf"), Semi: require("./assets/Geist600.ttf"), Mono: require("./assets/GeistMono400.ttf") })
    const [tab, setTab] = useState<Tab>("home")
    const [filter, setFilter] = useState(-1)
    const [closed, fold] = useState<string[]>([])
    const [detail, open] = useState<Item | null>()
    const [thread, select] = useState("")
    const link = useLink(thread)
    const [error, report] = useState("")
    const paired = web || (!!link.device && !link.device.ticket)
    function navigate(k: Tab, id = "") {
        setTab(k)
        select(id)
        open(undefined)
        report("")
    }
    async function refresh() {
        if (web) {
            setFilter(-1)
            return
        }
        try {
            report("")
            link.setBoard(await link.call<Board>({ cmd: "refresh" }))
        } catch (e) {
            report((e as Error).message)
        }
    }
    const { board } = link
    const { items, accent, light, dark } = board
    const groups = new Map<string, Item[]>()
    const kind = (i: Item) => (i.review ? 2 : i.pr ? 1 : 0)
    for (const i of items) {
        if (filter !== -1 && filter !== kind(i)) continue
        const key = i.review ? "Review requested" : i.repo
        groups.set(key, [...(groups.get(key) ?? []), i])
    }
    if (!fonts) return null
    const header = (
        <Box style={[s.row, s.bar, { borderBottomWidth: 1 }]}>
            <Image source={require("./assets/icon.png")} style={{ height: 26, width: 26, borderRadius: 6 }} />
            <T b n={17}>
                {tab === "home" ? "Gitboard" : tabs[tab]}
            </T>
            <Box style={{ flex: 1 }} />
            {tab === "home" && (
                <>
                    <Tap style={[s.btn, { backgroundColor: accent }]} onPress={() => open(null)}>
                        <T b n={13} c="white">
                            + New issue
                        </T>
                    </Tap>
                    <Tap accessibilityLabel="Refresh" style={{ padding: 6 }} onPress={refresh}>
                        <Symbol16 name="refresh" />
                    </Tap>
                </>
            )}
        </Box>
    )
    const dashboard = (
        <ScrollView contentContainerStyle={s.body}>
            <Box style={[s.row, { gap: 3, justifyContent: "space-between", flexWrap: "wrap" }]}>
                {["Issues", "Pull requests", "Reviews"].map((name, k) => {
                    const count = items.filter((i) => kind(i) === k).length
                    return (
                        <Tap
                            key={name}
                            disabled={!count}
                            style={[s.row, { gap: 5, paddingHorizontal: 6, height: 36, borderRadius: 6, backgroundColor: filter === k ? dark : bg }]}
                            onPress={() => setFilter(filter === k ? -1 : k)}
                        >
                            <T n={13} c={filter === k ? light : muted}>
                                {name}
                            </T>
                            <Box style={{ backgroundColor: filter === k ? bg : "#1f1f1f", borderRadius: 10, paddingHorizontal: 6 }}>
                                <T n={12} c={filter === k ? light : fg}>
                                    {count}
                                </T>
                            </Box>
                        </Tap>
                    )
                })}
            </Box>
            {[...groups].map(([key, rows]) => {
                const [owner, name] = key.split("/")
                const prs = rows.filter((i) => i.pr).length
                return (
                    <Box key={key} style={s.card}>
                        <Tap
                            style={[s.row, { paddingHorizontal: 10, minHeight: 42, backgroundColor: surface }]}
                            onPress={() => fold(closed.includes(key) ? closed.filter((x) => x !== key) : [...closed, key])}
                        >
                            <Symbol16 name={closed.includes(key) ? "right" : "down"} />
                            <Box style={{ flex: 1 }}>
                                <T b>
                                    {name ? (
                                        <>
                                            <T c={muted}>{owner} / </T>
                                            {name}
                                        </>
                                    ) : (
                                        key
                                    )}
                                </T>
                            </Box>
                            <T n={12} c={muted}>
                                {[rows.length - prs, prs]
                                    .map((n, i) => (n ? n + " " + (i ? "PR" : "issue") + (n === 1 ? "" : "s") : ""))
                                    .filter(Boolean)
                                    .join("  ·  ")}
                            </T>
                        </Tap>
                        {!closed.includes(key) &&
                            rows.map((i) => (
                                <Tap key={i.url} style={[s.row, s.entry]} onPress={() => open(i)}>
                                    <Symbol16 name={i.pr ? "pr" : "issue"} />
                                    <Box style={{ flex: 1, gap: 4 }}>
                                        <T>{i.title}</T>
                                        <Box style={s.row}>
                                            <T n={12} c={muted}>
                                                {i.review ? i.repo + "  " : ""}#{i.number}
                                            </T>
                                            {!!i.status && (
                                                <Box
                                                    style={[
                                                        s.row,
                                                        { gap: 5, backgroundColor: i.color + "18", paddingHorizontal: 7, borderRadius: 10, paddingVertical: 1 },
                                                    ]}
                                                >
                                                    <Dot color={i.color} />
                                                    <T n={11}>{i.status}</T>
                                                </Box>
                                            )}
                                        </Box>
                                    </Box>
                                    {!!i.ci && <Dot color={i.ci === "SUCCESS" ? "#3fb950" : i.ci === "FAILURE" ? "#f85149" : "#d29922"} />}
                                    <Symbol16 name="right" />
                                </Tap>
                            ))}
                    </Box>
                )
            })}
            {!items.length && <T c={muted}>You're all caught up</T>}
        </ScrollView>
    )
    return (
        <SafeAreaProvider>
            <SafeAreaView style={{ flex: 1, backgroundColor: surface }}>
                <StatusBar barStyle="light-content" />
                <KeyboardAvoidingView behavior={web ? undefined : "padding"} style={{ flex: 1, backgroundColor: bg }}>
                    {paired && header}
                    {paired && !web && link.status !== "Connected" && (
                        <Box style={s.entry}>
                            <T c={muted}>{link.status || "Connecting..."}</T>
                        </Box>
                    )}
                    {!!error && <T>{error}</T>}
                    {!paired || tab === "settings" ? (
                        <Pair link={link} />
                    ) : tab === "docker" ? (
                        <Docker link={link} />
                    ) : detail !== undefined ? (
                        <ItemScreen link={link} item={detail} back={() => open(undefined)} select={(id) => navigate("chat", id)} />
                    ) : tab === "home" ? (
                        dashboard
                    ) : (
                        <Chats key={thread} thread={thread} link={link} select={select} />
                    )}
                    {paired && (
                        <Box style={[s.row, s.bar, { borderTopWidth: 1, height: 66 }]}>
                            {(Object.keys(tabs) as Tab[]).map((k) => (
                                <Tap
                                    key={k}
                                    onPress={() => {
                                        navigate(k)
                                    }}
                                    style={{ flex: 1, alignItems: "center", gap: 3 }}
                                >
                                    <Box style={{ paddingHorizontal: 14, paddingVertical: 5, borderRadius: 6, backgroundColor: tab === k ? dark : surface }}>
                                        <Svg width={19} height={19} viewBox="0 0 24 24">
                                            <Path d={paths[k]} fillRule="evenodd" fill={k === tab ? light : muted} />
                                        </Svg>
                                    </Box>
                                    <T c={k === tab ? light : muted} n={11}>
                                        {tabs[k]}
                                    </T>
                                </Tap>
                            ))}
                        </Box>
                    )}
                </KeyboardAvoidingView>
            </SafeAreaView>
        </SafeAreaProvider>
    )
}
