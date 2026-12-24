import { useQueryClient } from "@tanstack/react-query"
import { api, type Bootstrap, type InstalledAddon, type MediaCollection, type Profile } from "./api"
import { coreValue, loadCatalog, type CatalogItem } from "./core"

/** Collections are offered as the catalogs of one more add-on, so Home and Discover treat both the same. */
const COLLECTIONS_ADDON = "conduit.collections"
export const COLLECTION_TYPE = "collection"

export const TMDB_LISTS = { franchise: "Franchise", person: "Person", network: "Network" }
export type TmdbListType = keyof typeof TMDB_LISTS

/** The titles each source of a collection has sent so far, or null for one that has ended. */
export type CollectionCursor = Array<string[] | null>

export function withCollections(
  addons: InstalledAddon[],
  collections: MediaCollection[] = [],
): InstalledAddon[] {
  if (collections.length === 0) return addons
  return [
    ...addons,
    {
      id: COLLECTIONS_ADDON,
      manifestId: COLLECTIONS_ADDON,
      manifestUrl: "",
      position: addons.length,
      enabled: true,
      manifest: {
        id: COLLECTIONS_ADDON,
        version: "1",
        name: "Collection",
        resources: ["catalog"],
        types: [COLLECTION_TYPE],
        catalogs: collections.map(({ id, name }) => ({ id, name, type: COLLECTION_TYPE })),
      },
    },
  ]
}

/** The collection a catalog from `withCollections` stands for, or undefined for an add-on's own. */
export function collectionFor(
  addonId: string,
  catalogId: string,
  collections: MediaCollection[] = [],
): MediaCollection | undefined {
  return addonId === COLLECTIONS_ADDON
    ? collections.find((collection) => collection.id === catalogId)
    : undefined
}

/** Loads one page of a collection. Sources whose add-on is missing are left out. */
export async function loadCollection(
  collection: MediaCollection,
  addons: InstalledAddon[],
  cursor: CollectionCursor = collection.sources.map(() => []),
): Promise<{ items: CatalogItem[]; next?: CollectionCursor }> {
  const pages = await Promise.allSettled(
    collection.sources.map(async (source, index): Promise<CatalogItem[]> => {
      const skip = cursor[index]?.length
      if (skip === undefined) return []
      if (source.kind === "title") {
        const { type, id, name, poster } = source
        return [{ type, id, name, poster }]
      }
      if (source.kind === "tmdb") {
        const list = `${encodeURIComponent(source.type)}/${encodeURIComponent(source.id)}`
        const path = `/v1/metadata/lists/${list}?skip=${skip}`
        return (await api<{ metas: CatalogItem[] }>(path)).metas
      }
      if (source.kind !== "catalog") return []
      const addon = addons.find((entry) => entry.enabled && entry.manifestId === source.addon)
      if (!addon) return []
      return loadCatalog(addon.manifestUrl, source.type, source.id, [
        ...(source.genre ? [{ name: "genre", value: source.genre }] : []),
        ...(skip > 0 ? [{ name: "skip", value: String(skip) }] : []),
      ])
    }),
  )
  const failed = pages.find((page) => page.status === "rejected")
  const sources = pages.map((page) => (page.status === "fulfilled" ? page.value : []))
  if (failed && sources.every((items) => items.length === 0)) throw failed.reason
  const next = sources.map((items, index) => {
    const sent = cursor[index]
    if (!sent || collection.sources[index]!.kind === "title") return null
    // An add-on without pages sends the same titles again.
    const known = new Set(sent)
    const keys = items.map((item) => `${item.type}:${item.id}`)
    return keys.every((key) => known.has(key)) ? null : [...sent, ...keys]
  })
  return {
    items: coreValue<CatalogItem[]>({ type: "mergeCollection", sources }),
    next: next.some((sent) => sent !== null) ? next : undefined,
  }
}

/** Saves or deletes one collection, then shows the profile the server answers with. */
export function useCollectionChanges(profileId: string) {
  const queryClient = useQueryClient()
  const change = async (id: string, init: RequestInit) => {
    const { profile } = await api<{ profile: Profile }>(
      `/v1/profiles/${profileId}/collections/${id}`,
      init,
    )
    await queryClient.cancelQueries({ queryKey: ["bootstrap"] })
    queryClient.setQueriesData<Bootstrap>({ queryKey: ["bootstrap"] }, (data) =>
      data
        ? {
            ...data,
            households: data.households.map((household) => ({
              ...household,
              profiles: household.profiles.map((candidate) =>
                candidate.id === profileId
                  ? { ...candidate, collections: profile.collections }
                  : candidate,
              ),
            })),
          }
        : data,
    )
  }
  return {
    save: ({ id, name, sources }: MediaCollection) =>
      change(id, { method: "PUT", body: JSON.stringify({ name, sources }) }),
    remove: (id: string) => change(id, { method: "DELETE" }),
  }
}
