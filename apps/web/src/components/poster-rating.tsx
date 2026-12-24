import { Star } from "lucide-react"
import { ratingOf } from "../lib/home-hero"

/** The IMDb rating on a poster, if its catalog sent one and the setting is on. */
export function PosterRating({ item }: { item: { imdbRating?: unknown } }) {
  const rating = ratingOf(item)
  if (!rating) return null
  return (
    <span
      className="pointer-events-none absolute left-2 top-2 hidden h-6 items-center gap-1 rounded-md bg-zinc-950/80 px-1.5 text-xs font-semibold tabular-nums text-white rated:flex"
      title={`IMDb ${rating}`}
    >
      <Star className="fill-current text-zinc-300" size={11} aria-hidden="true" />
      <span className="sr-only">IMDb rating </span>
      {rating}
    </span>
  )
}
