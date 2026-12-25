import { afterEach, expect, it, vi } from "vitest"
import { fillCinemetaGaps, hasCinemetaGaps, loadLiveDetails } from "./cinemeta"
import { loadMeta, type MetaItem } from "./core"
import { normalizeMetaItem } from "./metadata"

const base: MetaItem = { id: "tt1", type: "movie", name: "Original", fromCinemeta: true }
const live = { description: "Live, complete.", imdbRating: "8.4" }

afterEach(() => vi.unstubAllGlobals())

it.each([
  ["cut description", { description: "Cut sho...", imdbRating: "7.0" }, live, ["Live, complete.", "7.0"]],
  ["ellipsis character", { description: "Cut sho… ", imdbRating: "7.0" }, live, ["Live, complete.", "7.0"]],
  ["missing rating", { description: "Complete." }, live, ["Complete.", "8.4"]],
  ["both", { description: "Cut sho..." }, live, ["Live, complete.", "8.4"]],
  ["live also cut", { description: "Cut sho..." }, { ...live, description: "Also cu..." }, ["Cut sho...", "8.4"]],
  ["live has no description", { description: "Cut sho...", imdbRating: "7.0" }, { imdbRating: "8.4" }, ["Cut sho...", "7.0"]],
  ["unrated on both hosts", { description: "Complete." }, { description: live.description }, ["Complete.", undefined]],
])("fills only the gaps: %s", (_name, gaps, answer, [description, imdbRating]) => {
  const meta = { ...base, videos: [], ...gaps }
  expect(hasCinemetaGaps(meta)).toBe(true)
  const filled = fillCinemetaGaps(meta, answer)
  expect(filled).toEqual({ ...meta, description, imdbRating })
  expect(filled.videos).toBe(meta.videos)
})

it.each([
  ["complete details", { ...base, description: "Complete.", imdbRating: "7.0" }],
  ["another add-on", { ...base, fromCinemeta: false, description: "Cut sho..." }],
])("leaves %s alone", (_name, meta) => {
  expect(hasCinemetaGaps(meta)).toBe(false)
  expect(fillCinemetaGaps(meta, live)).toBe(meta)
})

it("knows which details came from Cinemeta, whatever an add-on claims", async () => {
  vi.stubGlobal("fetch", async () => Response.json({ meta: { ...base, description: "Cut sho..." } }))
  for (const [host, expected] of [
    ["v3-cinemeta.strem.io", true],
    ["v3-cinemeta.strem.io.example", false],
  ] as const) {
    const meta = await loadMeta(`https://${host}/manifest.json`, "movie", "tt1")
    expect(hasCinemetaGaps(normalizeMetaItem(meta, base)), host).toBe(expected)
  }
})

it("asks the live host once per answered title, with a time limit", async () => {
  const timeout = vi.spyOn(AbortSignal, "timeout")
  const fetchMock = vi.fn(async (_url: string, _init?: RequestInit) =>
    Response.json({ meta: { ...live, name: "Live" } }),
  )
  vi.stubGlobal("fetch", fetchMock)

  expect(await loadLiveDetails("movie", "tt-once")).toEqual(live)
  expect(await loadLiveDetails("movie", "tt-once")).toEqual(live)
  expect(fetchMock).toHaveBeenCalledTimes(1)
  expect(fetchMock.mock.calls[0]![0]).toBe("https://cinemeta-live.strem.io/meta/movie/tt-once.json")
  expect(timeout).toHaveBeenCalledWith(1_500)
  expect(fetchMock.mock.calls[0]![1]?.signal).toBe(timeout.mock.results[0]!.value)
})

it.each([
  ["HTTP error", async () => Response.json({ meta: live }, { status: 500 })],
  ["network failure", async () => Promise.reject(new TypeError("offline"))],
  ["invalid body", async () => new Response("not json")],
  ["no metadata", async () => Response.json({})],
])("does not remember a failure: %s", async (name, answer) => {
  vi.stubGlobal("fetch", answer)
  await expect(loadLiveDetails("movie", name)).rejects.toThrow()
  vi.stubGlobal("fetch", async () => Response.json({ meta: live }))
  expect(await loadLiveDetails("movie", name)).toEqual(live)
})
