import { createContext, useCallback, useContext, useState, type FormEvent, type ReactNode } from "react"
import { Layers } from "lucide-react"
import { apiErrorMessage, type MediaCollection, type Profile } from "../lib/api"
import { useCollectionChanges } from "../lib/collections"
import type { CatalogItem } from "../lib/core"
import type { PosterAction } from "./poster-action-menu"
import { Button } from "./ui/button"
import { Dialog } from "./ui/dialog"
import { Input } from "./ui/input"

const AddToCollection = createContext<((item: CatalogItem) => void) | undefined>(undefined)

/** Holds the window that poster menus open. Older servers have no collections, so menus leave it out. */
export function AddToCollectionProvider({
  profile,
  children,
}: {
  profile: Profile
  children: ReactNode
}) {
  const [item, setItem] = useState<CatalogItem>()
  const close = useCallback(() => setItem(undefined), [])
  return (
    <AddToCollection.Provider value={profile.collections ? setItem : undefined}>
      {children}
      {item && <AddToCollectionDialog profile={profile} item={item} onClose={close} />}
    </AddToCollection.Provider>
  )
}

export function useAddToCollectionAction(item: CatalogItem): PosterAction[] {
  const open = useContext(AddToCollection)
  if (!open) return []
  return [
    { label: "Add to collection…", icon: <Layers size={16} />, onSelect: () => open(item) },
  ]
}

function AddToCollectionDialog({
  profile,
  item,
  onClose,
}: {
  profile: Profile
  item: CatalogItem
  onClose: () => void
}) {
  const { save } = useCollectionChanges(profile.id)
  const [name, setName] = useState("")
  const [pending, setPending] = useState(false)
  const [error, setError] = useState("")
  const title = {
    kind: "title" as const,
    type: item.type,
    id: item.id,
    name: item.name,
    ...(item.poster ? { poster: item.poster } : {}),
  }
  const isItem = (source: MediaCollection["sources"][number]) =>
    source.kind === "title" && source.type === item.type && source.id === item.id

  const run = async (collection: MediaCollection) => {
    setPending(true)
    setError("")
    try {
      await save(collection)
      return true
    } catch (cause) {
      setError(apiErrorMessage(cause, "Unable to save the collection"))
      return false
    } finally {
      setPending(false)
    }
  }
  const create = async (event: FormEvent) => {
    event.preventDefault()
    const created = { id: crypto.randomUUID(), name: name.trim(), sources: [title] }
    if (created.name && (await run(created))) setName("")
  }

  return (
    <Dialog title={`Add ${item.name} to a collection`} busy={pending} onClose={onClose}>
      <div className="max-h-[50vh] overflow-y-auto">
        {profile.collections?.map((collection) => (
          <label
            key={collection.id}
            className="flex cursor-pointer items-center gap-3 rounded-lg px-2 py-2.5 text-sm text-zinc-200 hover:bg-zinc-900"
          >
            <input
              type="checkbox"
              className="size-4 shrink-0 accent-amber-400"
              checked={collection.sources.some(isItem)}
              disabled={pending}
              onChange={(event) =>
                void run({
                  ...collection,
                  sources: event.target.checked
                    ? [...collection.sources, title]
                    : collection.sources.filter((source) => !isItem(source)),
                })
              }
            />
            <span className="truncate">{collection.name}</span>
          </label>
        ))}
      </div>
      <form className="mt-3 flex gap-2" onSubmit={(event) => void create(event)}>
        <Input
          value={name}
          maxLength={120}
          placeholder="New collection"
          aria-label="New collection name"
          onChange={(event) => setName(event.target.value)}
        />
        <Button type="submit" variant="secondary" disabled={pending || !name.trim()}>
          Create
        </Button>
      </form>
      {error && (
        <p role="alert" className="mt-3 text-sm text-red-400">
          {error}
        </p>
      )}
    </Dialog>
  )
}
