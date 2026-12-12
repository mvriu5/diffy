/** Turns GitHub markdown/HTML into short readable plain text for tooltips. */
export function toPlainText(markdown: string): string {
  return markdown
    .replace(/<!--[\s\S]*?-->/g, "")
    .replace(/```suggestion[^\n]*\n([\s\S]*?)```/g, "Vorschlag: $1")
    .replace(/```[^\n]*\n?([\s\S]*?)```/g, "$1")
    .replace(/<img\b[^>]*>/gi, "[Bild]")
    .replace(/!\[[^\]]*\]\([^)]*\)/g, "[Bild]")
    .replace(/<[^>]+>/g, "")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/(\*\*|__)(.+?)\1/g, "$2")
    .replace(/^\s{0,3}(#{1,6}|>|[-*+])\s+/gm, "")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}
