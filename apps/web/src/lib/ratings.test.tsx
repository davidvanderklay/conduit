// @vitest-environment jsdom

import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import { act } from "react"
import { createRoot } from "react-dom/client"
import { expect, it, vi } from "vitest"
import { api } from "./api"
import { RatingLimitContext, useAllowedTitles } from "./ratings"

vi.mock("./api", async () => ({
  ...(await vi.importActual<typeof import("./api")>("./api")),
  api: vi.fn(),
}))

;(
  globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean }
).IS_REACT_ACT_ENVIRONMENT = true

const RATINGS: Record<string, string | null> = { tt1: "PG", tt2: "R", tt3: null, tt4: "TV-Y7" }

function List({ titles }: { titles: Array<{ id: string; type: string }> }) {
  return <p>{useAllowedTitles(titles).titles.map(({ id }) => id).join(" ")}</p>
}

it("shows a limited profile only titles with a rating within its limit", async () => {
  const asked: string[] = []
  vi.mocked(api).mockImplementation(async (_path, init) => {
    const { items } = JSON.parse(String(init?.body)) as {
      items: Array<{ id: string; type: string }>
    }
    asked.push(...items.map(({ type, id }) => `${type}:${id}`))
    // tt5 could not be checked.
    const checked = items.filter(({ id }) => id in RATINGS)
    return { certifications: checked.map((item) => ({ ...item, rating: RATINGS[item.id] })) }
  })
  const host = document.createElement("div")
  const root = createRoot(host)
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  const show = async (limit: number | null, titles: Array<{ id: string; type: string }>) => {
    await act(async () => {
      root.render(
        <QueryClientProvider client={client}>
          <RatingLimitContext value={limit}>
            <List titles={titles} />
          </RatingLimitContext>
        </QueryClientProvider>,
      )
    })
    await act(async () => new Promise((resolve) => setTimeout(resolve, 10)))
    return host.textContent
  }
  const movies = ["tt1", "tt2", "tt3", "tt5", "kitsu:1"].map((id) => ({ id, type: "movie" }))

  expect(await show(null, movies)).toBe("tt1 tt2 tt3 tt5 kitsu:1")
  expect(asked).toEqual([])
  expect(await show(10, movies)).toBe("tt1")
  expect(asked).toEqual(["movie:tt1", "movie:tt2", "movie:tt3", "movie:tt5"])
  // The next page asks only for what is new, and again for what could not be checked.
  asked.length = 0
  expect(await show(10, [...movies, { id: "tt4", type: "tv" }])).toBe("tt1 tt4")
  expect(asked).toEqual(["movie:tt5", "series:tt4"])
  act(() => root.unmount())
})
