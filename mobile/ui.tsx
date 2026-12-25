import React from "react"
import { View as Box, Text, StyleSheet as S } from "react-native"
import Svg, { Path, Circle } from "react-native-svg"
export const fg = "#ededed",
    muted = "#a1a1a1",
    line = "#242424",
    surface = "#111111",
    bg = "#0b0b0b"
export const s = S.create({
    row: { flexDirection: "row", alignItems: "center", gap: 8 },
    card: { borderRadius: 8, borderColor: line, borderWidth: 1, overflow: "hidden" },
    entry: { paddingHorizontal: 12, paddingVertical: 11, borderTopWidth: 1, borderColor: line },
    btn: { paddingHorizontal: 12, paddingVertical: 9, borderRadius: 6, alignItems: "center" },
    bar: { backgroundColor: surface, paddingHorizontal: 16, height: 58, borderColor: line },
    body: { padding: 14, gap: 12 },
})
export function T({ children, c = fg, n = 14, b = false }: { children: React.ReactNode; c?: string; n?: number; b?: boolean }) {
    return <Text style={{ fontFamily: b ? "Semi" : "Geist", color: c, fontSize: n, lineHeight: n + 5 }}>{children}</Text>
}
export function Dot({ color }: { color: string }) {
    return <Box style={{ width: 7, height: 7, borderRadius: 4, backgroundColor: color }} />
}
export function Symbol16({ name }: { name: string }) {
    return (
        <Svg width={16} height={16} viewBox="0 0 16 16" stroke={muted} strokeWidth={1.4} fill="none" strokeLinecap="round" strokeLinejoin="round">
            {name === "issue" ? (
                <>
                    <Circle cx={8} cy={8} r={6.25} />
                    <Circle cx={8} cy={8} r={1} fill={muted} />
                </>
            ) : name === "pr" ? (
                <>
                    <Circle cx={4} cy={3} r={1.7} />
                    <Circle cx={4} cy={13} r={1.7} />
                    <Circle cx={12} cy={13} r={1.7} />
                    <Path d="M4 5v6M12 11V6q0-3-3-3H8m2-2L8 3l2 2" />
                </>
            ) : (
                <Path d={name === "refresh" ? "M14 8a6 6 0 1 1-2-4l1 1M13 1v4H9" : name === "down" ? "M4 6l4 4 4-4" : "m6 4 4 4-4 4"} />
            )}
        </Svg>
    )
}
