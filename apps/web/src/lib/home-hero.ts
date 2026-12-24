import type { CatalogItem } from "./core"

/** How many titles of the first row take turns, one a day. */
const TURNS = 10
const DAY_MS = 24 * 60 * 60 * 1000

/** The title at the top of Home, out of the rows Home already has. The same one all day. */
export function heroTitle(rows: CatalogItem[][], now = new Date()): CatalogItem | undefined {
  const day = Math.floor((now.getTime() - now.getTimezoneOffset() * 60_000) / DAY_MS)
  for (const row of rows) {
    const titles = row.filter((item) => item.background).slice(0, TURNS)
    if (titles.length) return titles[day % titles.length]
  }
}

/** Add-ons send ratings as text or numbers, and some send 0 or "N/A" for none. */
export function ratingOf(item: { imdbRating?: unknown }): string | undefined {
  const { imdbRating } = item
  const rating =
    typeof imdbRating === "string" || typeof imdbRating === "number" ? Number(imdbRating) : 0
  return rating > 0 && rating <= 10 ? rating.toFixed(1) : undefined
}
