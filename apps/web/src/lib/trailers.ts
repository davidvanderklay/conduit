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

/** A place beside the poster, so that it can still be pressed. Above it if there is room, or none at all. */
export function trailerBox(
  poster: Box,
  screen: { width: number; height: number },
): Box | undefined {
  const width = 400
  const height = 225
  const between = (low: number, value: number, high: number) =>
    Math.max(low, Math.min(value, high))
  const left = between(
    GAP,
    poster.left + poster.width / 2 - width / 2,
    screen.width - GAP - width,
  )
  const top = between(HEADER + GAP, poster.top, screen.height - GAP - height)
  return [
    { left, top: poster.top - GAP - height },
    { left, top: poster.top + poster.height + GAP },
    { left: poster.left + poster.width + GAP, top },
    { left: poster.left - GAP - width, top },
  ]
    .map((place) => ({ ...place, width, height }))
    .find(
      (box) =>
        box.left >= GAP &&
        box.top >= HEADER + GAP &&
        box.left + width <= screen.width - GAP &&
        box.top + height <= screen.height - GAP,
    )
}
