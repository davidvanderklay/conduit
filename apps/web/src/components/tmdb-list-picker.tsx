import { useEffect, useState } from "react"
import { keepPreviousData, useQuery } from "@tanstack/react-query"
import { api, apiErrorMessage, type CollectionSource } from "../lib/api"
import type { TmdbListType } from "../lib/collections"
import { Input } from "./ui/input"

interface FoundList {
  id: string
  name: string
  detail?: string
  image?: string
}

const hints: Record<TmdbListType, string> = {
  franchise: "Star Wars, Toy Story, …",
  person: "An actor, director, or writer",
  network: "HBO, Netflix, BBC One, …",
}

/** Finds a franchise, person, or network on TMDB to put into a collection. */
export function TmdbListPicker({
  type,
  onPick,
}: {
  type: TmdbListType
  onPick: (source: CollectionSource) => void
}) {
  const [text, setText] = useState("")
  const [query, setQuery] = useState("")
  useEffect(() => {
    const timeout = window.setTimeout(() => setQuery(text.trim()), 350)
    return () => window.clearTimeout(timeout)
  }, [text])
  const found = useQuery({
    queryKey: ["tmdb-lists", type, query],
    queryFn: () =>
      api<{ lists: FoundList[] }>(`/v1/metadata/lists?${new URLSearchParams({ type, query })}`),
    enabled: query !== "",
    placeholderData: keepPreviousData,
  })
  const lists = query ? found.data?.lists : undefined

  return (
    <>
      <Input
        value={text}
        maxLength={100}
        placeholder={hints[type]}
        aria-label={`Search for a ${type}`}
        onChange={(event) => setText(event.target.value)}
      />
      {lists && lists.length > 0 && (
        <div className="max-h-56 overflow-y-auto">
          {lists.map(({ id, name, detail, image }) => (
            <button
              key={id}
              type="button"
              className="flex w-full items-center gap-3 rounded-lg p-2 text-left transition hover:bg-white/[.05]"
              onClick={() => {
                onPick({ kind: "tmdb", type, id, name })
                setText("")
                setQuery("")
              }}
            >
              <span className="grid h-10 w-14 shrink-0 place-items-center">
                {image && <img src={image} alt="" className="max-h-10 max-w-14 rounded" />}
              </span>
              <span className="min-w-0">
                <span className="block truncate text-sm text-zinc-200">{name}</span>
                {detail && <span className="block truncate text-xs text-zinc-400">{detail}</span>}
              </span>
            </button>
          ))}
        </div>
      )}
      {query && found.isError && (
        <p role="alert" className="text-xs text-red-400">
          {apiErrorMessage(found.error, "Unable to search TMDB")}
        </p>
      )}
      {lists?.length === 0 && <p className="text-xs text-zinc-400">Nothing found.</p>}
    </>
  )
}
