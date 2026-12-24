import { useState } from "react"
import { ArrowDown, ArrowUp, Pencil, Plus, Trash2, X } from "lucide-react"
import {
  apiErrorMessage,
  type CollectionSource,
  type InstalledAddon,
  type MediaCollection,
  type Profile,
} from "../lib/api"
import { formatCatalogTitle } from "../lib/catalog-title"
import { TMDB_LISTS, useCollectionChanges, type TmdbListType } from "../lib/collections"
import { genreFilterOptions } from "../lib/discover"
import { Button } from "./ui/button"
import { Dialog } from "./ui/dialog"
import { Input } from "./ui/input"
import { Section } from "./ui/section"
import { Select } from "./ui/select"
import { TmdbListPicker } from "./tmdb-list-picker"

/** Makes, edits, and deletes a profile's collections. Home rows orders and hides them. */
export function CollectionsSettings({
  profile,
  addons,
  tmdbListsEnabled,
}: {
  profile: Profile
  addons: InstalledAddon[]
  tmdbListsEnabled: boolean
}) {
  const { save, remove } = useCollectionChanges(profile.id)
  const [editing, setEditing] = useState<MediaCollection>()
  const [pending, setPending] = useState(false)
  const [error, setError] = useState("")
  const collections = profile.collections ?? []

  const run = async (action: () => Promise<void>) => {
    setPending(true)
    setError("")
    try {
      await action()
      setEditing(undefined)
    } catch (cause) {
      setError(apiErrorMessage(cause, "Unable to save the collection"))
    } finally {
      setPending(false)
    }
  }
  const edit = (collection: MediaCollection) => {
    setError("")
    setEditing(collection)
  }

  return (
    <Section
      title="Collections"
      actions={
        <Button
          size="sm"
          variant="ghost"
          onClick={() => edit({ id: crypto.randomUUID(), name: "", sources: [] })}
        >
          <Plus size={14} /> New collection
        </Button>
      }
    >
      {error && !editing && (
        <p role="alert" className="px-5 pt-4 text-sm text-red-400">
          {error}
        </p>
      )}
      {collections.length === 0 && (
        <p className="p-5 text-sm text-zinc-400">
          Put catalogs and titles together in one row on Home.
        </p>
      )}
      {collections.map((collection, index) => (
        <div
          key={collection.id}
          className={`flex items-center gap-1 px-5 py-2.5 ${index > 0 ? "border-t border-zinc-800" : ""}`}
        >
          <div className="min-w-0 flex-1">
            <p className="truncate text-sm font-medium text-zinc-200">{collection.name}</p>
            <p className="truncate text-xs text-zinc-400">{summary(collection)}</p>
          </div>
          <Button
            size="icon"
            variant="ghost"
            className="size-8"
            aria-label={`Edit ${collection.name}`}
            onClick={() => edit(collection)}
          >
            <Pencil size={15} />
          </Button>
          <Button
            size="icon"
            variant="ghost"
            className="size-8"
            aria-label={`Delete ${collection.name}`}
            disabled={pending}
            onClick={() => {
              if (window.confirm(`Delete ${collection.name}?`)) {
                void run(() => remove(collection.id))
              }
            }}
          >
            <Trash2 size={15} />
          </Button>
        </div>
      ))}
      {editing && (
        <CollectionEditor
          collection={editing}
          isNew={!collections.some(({ id }) => id === editing.id)}
          addons={addons}
          tmdbListsEnabled={tmdbListsEnabled}
          pending={pending}
          error={error}
          onSave={(collection) => void run(() => save(collection))}
          onClose={() => setEditing(undefined)}
        />
      )}
    </Section>
  )
}

function CollectionEditor({
  collection,
  isNew,
  addons,
  tmdbListsEnabled,
  pending,
  error,
  onSave,
  onClose,
}: {
  collection: MediaCollection
  isNew: boolean
  addons: InstalledAddon[]
  tmdbListsEnabled: boolean
  pending: boolean
  error: string
  onSave: (collection: MediaCollection) => void
  onClose: () => void
}) {
  const [name, setName] = useState(collection.name)
  const [sources, setSources] = useState(collection.sources)
  const [from, setFrom] = useState<"catalog" | TmdbListType>("catalog")
  const catalogs = collectionCatalogs(addons)
  const [chosen, setChosen] = useState(0)
  const [genre, setGenre] = useState("")
  const current = catalogs[chosen]
  const genreExtra = current?.catalog.extra?.find((extra) => extra.name === "genre")
  const genres = genreFilterOptions(genreExtra)
  // A catalog that needs a genre starts with its first one.
  const shownGenre = genres.some(([value]) => value === genre) ? genre : (genres[0]?.[0] ?? "")
  const move = (index: number, offset: number) => {
    const next = [...sources]
    next.splice(index + offset, 0, ...next.splice(index, 1))
    setSources(next)
  }
  const add = (added: CollectionSource) => {
    if (!sources.some((source) => sourceKey(source) === sourceKey(added))) {
      setSources([...sources, added])
    }
  }

  return (
    <Dialog title={isNew ? "New collection" : "Edit collection"} busy={pending} onClose={onClose}>
      <Input
        value={name}
        maxLength={120}
        placeholder="Name"
        aria-label="Collection name"
        autoFocus
        onChange={(event) => setName(event.target.value)}
      />
      <div className="mt-3 max-h-[40vh] overflow-y-auto">
        {sources.map((source, index) => {
          const [title, detail] = sourceLabel(source, addons)
          return (
            <div key={sourceKey(source)} className="flex items-center gap-1 py-1.5">
              <Button
                size="icon"
                variant="ghost"
                className="size-8"
                aria-label={`Move ${title} up`}
                disabled={index === 0}
                onClick={() => move(index, -1)}
              >
                <ArrowUp size={15} />
              </Button>
              <Button
                size="icon"
                variant="ghost"
                className="size-8"
                aria-label={`Move ${title} down`}
                disabled={index === sources.length - 1}
                onClick={() => move(index, 1)}
              >
                <ArrowDown size={15} />
              </Button>
              <div className="min-w-0 flex-1 px-1">
                <p className="truncate text-sm text-zinc-200">{title}</p>
                <p className="truncate text-xs text-zinc-400">{detail}</p>
              </div>
              <Button
                size="icon"
                variant="ghost"
                className="size-8"
                aria-label={`Remove ${title}`}
                onClick={() => setSources(sources.filter((_, other) => other !== index))}
              >
                <X size={15} />
              </Button>
            </div>
          )
        })}
      </div>
      {tmdbListsEnabled && (
        <div className="mt-3 space-y-2 border-t border-zinc-800 pt-4">
          <Select
            label="Add from"
            className="sm:w-full"
            value={from}
            onChange={setFrom}
            options={[
              ["catalog", "Add-on catalog"],
              ...(Object.entries(TMDB_LISTS) as Array<[TmdbListType, string]>),
            ]}
          />
          {from !== "catalog" && <TmdbListPicker key={from} type={from} onPick={add} />}
        </div>
      )}
      {current && from === "catalog" && (
        <div
          className={`flex flex-wrap gap-2 ${tmdbListsEnabled ? "mt-2" : "mt-3 border-t border-zinc-800 pt-4"}`}
        >
          <Select
            label="Catalog"
            className="sm:w-auto sm:min-w-0 sm:flex-1"
            value={String(chosen)}
            onChange={(value) => {
              setChosen(Number(value))
              setGenre("")
            }}
            options={catalogs.map(({ label }, index) => [String(index), label])}
          />
          {genreExtra && (
            <Select
              label="Genre"
              className="sm:w-36"
              value={shownGenre}
              onChange={setGenre}
              options={genres}
            />
          )}
          <Button
            variant="secondary"
            onClick={() =>
              add({
                kind: "catalog",
                addon: current.addon.manifestId,
                type: current.catalog.type,
                id: current.catalog.id,
                ...(shownGenre ? { genre: shownGenre } : {}),
              })
            }
          >
            Add
          </Button>
        </div>
      )}
      <p className="mt-3 text-xs text-zinc-400">
        Add single titles from the menu on their posters.
      </p>
      {error && (
        <p role="alert" className="mt-3 text-sm text-red-400">
          {error}
        </p>
      )}
      <div className="mt-5 flex justify-end">
        <Button
          disabled={pending || !name.trim()}
          onClick={() => onSave({ id: collection.id, name: name.trim(), sources })}
        >
          {pending ? "Saving…" : "Save"}
        </Button>
      </div>
    </Dialog>
  )
}

/** Catalogs that need nothing but a genre. A second copy of an add-on repeats the first one's. */
function collectionCatalogs(addons: InstalledAddon[]) {
  const enabled = addons.filter((addon) => addon.enabled)
  return enabled
    .filter((addon) => enabled.find((other) => other.manifestId === addon.manifestId) === addon)
    .flatMap((addon) =>
      addon.manifest.catalogs
        .filter((catalog) =>
          (catalog.extra ?? []).every((extra) => !extra.isRequired || extra.name === "genre"),
        )
        .map((catalog) => ({
          addon,
          catalog,
          label: `${formatCatalogTitle(catalog.name ?? catalog.id, catalog.type)} · ${addon.manifest.name}`,
        })),
    )
}

function sourceKey(source: CollectionSource): string {
  if (source.kind === "title" || source.kind === "tmdb") {
    return JSON.stringify([source.kind, source.type, source.id])
  }
  if (source.kind !== "catalog") return JSON.stringify(source)
  return JSON.stringify([source.kind, source.addon, source.type, source.id, source.genre])
}

function sourceLabel(source: CollectionSource, addons: InstalledAddon[]): [string, string] {
  if (source.kind === "title") return [source.name, "Title"]
  if (source.kind === "tmdb") {
    return [source.name, TMDB_LISTS[source.type as TmdbListType] ?? source.type]
  }
  if (source.kind !== "catalog") return ["Unknown source", "Update conduit to see what this is"]
  const addon = addons.find((entry) => entry.manifestId === source.addon)
  const catalog = addon?.manifest.catalogs.find(
    (entry) => entry.id === source.id && entry.type === source.type,
  )
  const title = formatCatalogTitle(catalog?.name ?? source.id, source.type)
  return [
    source.genre ? `${title} · ${source.genre}` : title,
    addon?.manifest.name ?? `${source.addon} is not installed`,
  ]
}

function summary({ sources }: MediaCollection): string {
  const count = (kind: CollectionSource["kind"]) =>
    sources.filter((source) => source.kind === kind).length
  const parts = [
    // Sources only a newer version knows count as catalogs.
    [sources.length - count("title") - count("tmdb"), "catalog"] as const,
    [count("tmdb"), "TMDB list"] as const,
    [count("title"), "title"] as const,
  ]
  const shown = parts.filter(([number]) => number > 0)
  return (
    shown.map(([number, name]) => `${number} ${name}${number === 1 ? "" : "s"}`).join(" · ") ||
    "Empty"
  )
}
