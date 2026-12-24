import type { MediaCollection } from "./db/schema.js"

export const MAX_COLLECTIONS = 50
const MAX_SOURCES = 200
const MAX_UNKNOWN_SOURCE_LENGTH = 4096

/** Checks a collection from a client or an import, and drops fields it does not know. */
export function parseCollection(value: unknown, path = "collection"): MediaCollection {
  const collection = record(value, path)
  if (!Array.isArray(collection.sources)) throw new Error(`${path}.sources must be an array`)
  if (collection.sources.length > MAX_SOURCES) {
    throw new Error(`${path}.sources exceeds ${MAX_SOURCES} items`)
  }
  const id = text(collection.id, `${path}.id`, 64)
  if (!/^[\w-]+$/.test(id)) {
    throw new Error(`${path}.id can only have letters, digits, hyphens and underscores`)
  }
  return {
    id,
    name: text(collection.name, `${path}.name`, 120).trim(),
    sources: collection.sources.map((source, index) =>
      parseSource(source, `${path}.sources[${index}]`),
    ),
  }
}

export function parseCollections(value: unknown): MediaCollection[] {
  if (!Array.isArray(value)) throw new Error("collections must be an array")
  if (value.length > MAX_COLLECTIONS) {
    throw new Error(`collections exceeds ${MAX_COLLECTIONS} items`)
  }
  const collections = value.map((item, index) => parseCollection(item, `collections[${index}]`))
  if (new Set(collections.map(({ id }) => id)).size !== collections.length) {
    throw new Error("collections must have different ids")
  }
  return collections
}

/** Replaces the collection with the same id where it is, or adds it at the end. */
export function putCollection(
  collections: MediaCollection[],
  collection: MediaCollection,
): MediaCollection[] {
  return collections.some(({ id }) => id === collection.id)
    ? collections.map((current) => (current.id === collection.id ? collection : current))
    : [...collections, collection]
}

function parseSource(value: unknown, path: string): MediaCollection["sources"][number] {
  const source = record(value, path)
  const kind = text(source.kind, `${path}.kind`, 50)
  if (kind !== "catalog" && kind !== "title" && kind !== "tmdb") {
    // From a newer version. Clients skip it, and it has to survive an edit or an import here.
    if (JSON.stringify(source).length > MAX_UNKNOWN_SOURCE_LENGTH) {
      throw new Error(`${path} exceeds ${MAX_UNKNOWN_SOURCE_LENGTH} characters`)
    }
    return source as MediaCollection["sources"][number]
  }
  const type = text(source.type, `${path}.type`, 50)
  const id = text(source.id, `${path}.id`, 512)
  if (kind === "catalog") {
    return {
      kind: "catalog",
      addon: text(source.addon, `${path}.addon`, 500),
      type,
      id,
      ...(source.genre == null ? {} : { genre: text(source.genre, `${path}.genre`, 200) }),
    }
  }
  const name = text(source.name, `${path}.name`, 500)
  if (kind === "tmdb") return { kind: "tmdb", type, id, name }
  return {
    kind: "title",
    type,
    id,
    name,
    ...(source.poster == null ? {} : { poster: text(source.poster, `${path}.poster`, 4096) }),
  }
}

function record(value: unknown, path: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error(`${path} must be an object`)
  }
  return value as Record<string, unknown>
}

function text(value: unknown, path: string, max: number): string {
  if (typeof value !== "string" || !value.trim() || value.length > max) {
    throw new Error(`${path} must be a string between 1 and ${max} characters`)
  }
  return value
}
