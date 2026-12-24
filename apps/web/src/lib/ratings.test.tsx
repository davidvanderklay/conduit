// @vitest-environment jsdom

import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import { act } from "react"
import { createRoot } from "react-dom/client"
import { expect, it, vi } from "vitest"
import { api } from "./api"
import { RatingGate } from "../components/rating-limit"
import { RatingLimitContext, catalogTitle, ratingLimitFields, useAllowedTitles } from "./ratings"

vi.mock("./api", async () => ({
  ...(await vi.importActual<typeof import("./api")>("./api")),
  api: vi.fn(),
}))

;(
  globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean }
).IS_REACT_ACT_ENVIRONMENT = true

const RATINGS: Record<string, string | null> = { tt1: "PG", tt2: "R", tt3: null, tt4: "TV-Y7" }

function List({ titles }: { titles: Array<{ id: string; type: string }> }) {
  return <p>{useAllowedTitles(titles, catalogTitle).items.map(({ id }) => id).join(" ")}</p>
}

function answerWith(ratings: Record<string, string | null>, asked: string[] = []) {
  vi.mocked(api).mockImplementation(async (_path, init) => {
    const { items } = JSON.parse(String(init?.body)) as {
      items: Array<{ id: string; type: string }>
    }
    asked.push(...items.map(({ type, id }) => `${type}:${id}`))
    // A title that is not here could not be checked.
    const checked = items.filter(({ id }) => id in ratings)
    return { certifications: checked.map((item) => ({ ...item, rating: ratings[item.id] })) }
  })
}

/** Waits for the lookup to finish and for its answer to be shown. */
async function settle(client: QueryClient) {
  await act(async () => {
    await vi.waitFor(() => expect(client.isFetching()).toBe(0))
    await new Promise((resolve) => setTimeout(resolve, 10))
  })
}

it("shows a limited profile only titles with a rating within its limit", async () => {
  const asked: string[] = []
  answerWith(RATINGS, asked)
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
    await settle(client)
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

it("keeps a title closed until it is known to be within the limit", async () => {
  answerWith({ tt11: "PG", tt12: "R" })
  const host = document.createElement("div")
  const root = createRoot(host)
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  const open = async (id: string) => {
    const seen: string[] = []
    const look = () => seen.push(host.textContent ?? "")
    act(() =>
      root.render(
        <QueryClientProvider client={client}>
          <RatingLimitContext value={10}>
            <RatingGate item={{ id, type: "movie", name: "Film" }} onClose={() => undefined}>
              playing
            </RatingGate>
          </RatingLimitContext>
        </QueryClientProvider>,
      ),
    )
    look()
    await settle(client)
    look()
    return seen
  }

  expect(await open("tt11")).toEqual([expect.stringContaining("Checking"), "playing"])
  // Going from one title to the next must not show the second one first.
  expect(await open("tt12")).toEqual([
    expect.stringContaining("Checking"),
    expect.stringContaining("Not available in this profile"),
  ])
  vi.mocked(api).mockRejectedValue(new Error("offline"))
  expect((await open("tt13"))[1]).toContain("could not be checked")
  act(() => root.unmount())
})

it("sends a limit only when it changes, and lets a kids profile follow the default", () => {
  const kids = { id: "kids", name: "Juno", isKids: true, ratingLimit: 10 }
  expect(ratingLimitFields({ isKids: true, limit: 10 }, kids)).toEqual({})
  expect(ratingLimitFields({ isKids: true, limit: 10 })).toEqual({ ratingLimit: null })
  expect(ratingLimitFields({ isKids: true, limit: 14 }, kids)).toEqual({ ratingLimit: 14 })
  expect(ratingLimitFields({ isKids: false, limit: null }, kids)).toEqual({ ratingLimit: null })
})
