import { beforeEach, describe, expect, it, vi } from "vitest"
import type { InstalledAddon, MediaCollection } from "./api"
import { collectionFor, loadCollection, withCollections } from "./collections"
import { arrangeHomeRows } from "./home-rows"

const loadCatalog = vi.hoisted(() => vi.fn())
const api = vi.hoisted(() => vi.fn())
vi.mock("./core", async (original) => ({ ...(await original<object>()), loadCatalog }))
vi.mock("./api", async (original) => ({ ...(await original<object>()), api }))

const addon: InstalledAddon = {
  id: "install",
  manifestId: "cinemeta",
  manifestUrl: "https://cinemeta.example/manifest.json",
  position: 0,
  enabled: true,
  manifest: {
    id: "cinemeta",
    version: "1",
    name: "Cinemeta",
    resources: ["catalog"],
    types: ["movie"],
    catalogs: [{ id: "top", type: "movie", name: "Popular" }],
  },
}
const heists: MediaCollection = {
  id: "heists",
  name: "Heists",
  sources: [
    { kind: "title", type: "movie", id: "heat", name: "Heat" },
    { kind: "catalog", addon: "cinemeta", type: "movie", id: "top", genre: "Crime" },
    { kind: "catalog", addon: "gone", type: "movie", id: "top" },
  ],
}
const movie = (id: string) => ({ type: "movie", id, name: id })

describe("collections", () => {
  beforeEach(() => {
    loadCatalog.mockReset()
  })

  it("are Home rows that start at the top", () => {
    const rows = arrangeHomeRows(withCollections([addon], [heists]), [
      { key: "cinemeta:movie:top", enabled: true },
    ])
    expect(rows.map((row) => row.title)).toEqual(["Heists", "Popular · Movies"])
    expect(collectionFor(rows[0]!.addonId, rows[0]!.catalogId, [heists])).toBe(heists)
    expect(collectionFor(rows[1]!.addonId, rows[1]!.catalogId, [heists])).toBeUndefined()
  })

  it("page the lists that the server gets from TMDB", async () => {
    const sources = [{ kind: "tmdb" as const, type: "person", id: "31", name: "Tom Hanks" }]
    const hanks = { id: "hanks", name: "Hanks", sources }
    api.mockResolvedValueOnce({ metas: [movie("big")] }).mockResolvedValueOnce({ metas: [] })
    const first = await loadCollection(hanks, [])
    expect(first).toEqual({ items: [movie("big")], next: [["movie:big"]] })
    expect(await loadCollection(hanks, [], first.next)).toEqual({ items: [] })
    expect(api).toHaveBeenLastCalledWith("/v1/metadata/lists/person/31?skip=1")

    // An import can hold any text here, and it must not lead to another address.
    const odd = { ...hanks, sources: [{ ...sources[0]!, type: "../../profiles?", id: "a/b" }] }
    api.mockResolvedValueOnce({ metas: [] })
    await loadCollection(odd, [])
    expect(api).toHaveBeenLastCalledWith("/v1/metadata/lists/..%2F..%2Fprofiles%3F/a%2Fb?skip=0")
  })

  it("load titles once and then only page the catalogs", async () => {
    loadCatalog.mockResolvedValueOnce([movie("ronin"), movie("heat"), movie("thief")])
    const first = await loadCollection(heists, [addon])
    expect(first.items.map(({ id }) => id)).toEqual(["heat", "ronin", "thief"])
    expect(first.next).toEqual([null, ["movie:ronin", "movie:heat", "movie:thief"], null])

    loadCatalog.mockResolvedValueOnce([])
    expect(await loadCollection(heists, [addon], first.next)).toEqual({ items: [] })
    expect(loadCatalog).toHaveBeenLastCalledWith(addon.manifestUrl, "movie", "top", [
      { name: "genre", value: "Crime" },
      { name: "skip", value: "3" },
    ])
  })

  it("end a catalog only when it repeats itself", async () => {
    loadCatalog.mockResolvedValueOnce([movie("heat")])
    const first = await loadCollection(heists, [addon])
    // Nothing new for the collection, but new for the catalog.
    loadCatalog.mockResolvedValueOnce([movie("ronin")])
    const second = await loadCollection(heists, [addon], first.next)
    expect(second.next).toEqual([null, ["movie:heat", "movie:ronin"], null])
    loadCatalog.mockResolvedValueOnce([movie("heat"), movie("ronin")])
    expect((await loadCollection(heists, [addon], second.next)).next).toBeUndefined()
  })

  it("show what loaded when one catalog fails", async () => {
    loadCatalog.mockRejectedValue(new Error("offline"))
    const partial = await loadCollection(heists, [addon])
    expect(partial.items.map(({ id }) => id)).toEqual(["heat"])
    const catalogOnly = { ...heists, sources: [heists.sources[1]!] }
    await expect(loadCollection(catalogOnly, [addon])).rejects.toThrow("offline")
  })
})
