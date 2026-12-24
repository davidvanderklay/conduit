/** The YouTube id of a title's first trailer, as its catalog sent it. */
export function trailerOf(item: { trailers?: unknown; trailerStreams?: unknown }): string | undefined {
  const ids = [item.trailers, item.trailerStreams]
    .flatMap((list) => (Array.isArray(list) ? list : []))
    .flatMap((entry) => [entry?.source, entry?.ytId, entry?.youtubeId])
  return ids.find((id): id is string => typeof id === "string" && /^[\w-]{11}$/.test(id))
}

export interface Box {
  left: number
  top: number
  width: number
  height: number
}

const HEADER = 64
const GAP = 8

/** Where a trailer goes: above its poster, or below when the header is in the way. Never off the screen. */
export function trailerBox(poster: Box, screen: { width: number; height: number }): Box {
  const width = Math.min(400, screen.width - GAP * 2)
  const height = (width * 9) / 16
  const middle = poster.left + poster.width / 2 - width / 2
  const above = poster.top - GAP - height
  const below = poster.top + poster.height + GAP
  return {
    left: Math.max(GAP, Math.min(middle, screen.width - GAP - width)),
    top: above >= HEADER + GAP ? above : Math.min(below, screen.height - GAP - height),
    width,
    height,
  }
}
