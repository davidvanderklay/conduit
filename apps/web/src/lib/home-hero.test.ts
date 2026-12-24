import { expect, it } from "vitest"
import type { CatalogItem } from "./core"
import { heroTitle, ratingOf } from "./home-hero"

const title = (id: string, background?: string): CatalogItem => ({
  id,
  type: "movie",
  name: id,
  background,
})

it("shows one title with a picture a day, from the first row that has any", () => {
  const rows = [[title("plain")], [title("bare"), title("a", "a.jpg"), title("b", "b.jpg")]]
  const on = (day: number, hour: number) => heroTitle(rows, new Date(2026, 0, day, hour))?.id
  expect(on(1, 1)).toBe(on(1, 23))
  expect([on(1, 12), on(2, 12)].sort()).toEqual(["a", "b"])
  expect(heroTitle([[title("plain")]])).toBeUndefined()
})

it("only shows real ratings", () => {
  const ratings = ["8.4", 9, "0", "N/A", undefined, null, "", true, {}]
  expect(ratings.map((imdbRating) => ratingOf({ imdbRating }))).toEqual([
    "8.4",
    "9.0",
    ...Array(7).fill(undefined),
  ])
})
