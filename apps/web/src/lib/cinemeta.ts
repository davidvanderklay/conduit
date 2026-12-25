import { loadCinemetaLiveMeta, type MetaItem } from "./core"
import { normalizeMetaItem } from "./metadata"

type LiveDetails = Pick<MetaItem, "description" | "imdbRating">

/** What the live host answered. Outlives the query cache, which signing out clears. */
const answers = new Map<string, LiveDetails>()

function isCut(description?: string): boolean {
  return /(?:\.\.\.|…)$/.test(description?.trimEnd() ?? "")
}

/** Whether Cinemeta cut the description mid-word or left out the rating. */
export function hasCinemetaGaps(meta: MetaItem): boolean {
  return meta.fromCinemeta === true && (isCut(meta.description) || !meta.imdbRating)
}

/** Asks Cinemeta's live host, which usually has both, once per title. */
export async function loadLiveDetails(type: string, id: string): Promise<LiveDetails> {
  const key = JSON.stringify([type, id])
  const known = answers.get(key)
  if (known) return known
  const raw = await loadCinemetaLiveMeta(type, id)
  const { description, imdbRating } = normalizeMetaItem(raw, { id, type, name: "" })
  const answer = { description, imdbRating }
  answers.set(key, answer)
  return answer
}

export function fillCinemetaGaps(meta: MetaItem, live?: LiveDetails): MetaItem {
  if (!live || !hasCinemetaGaps(meta)) return meta
  const better = isCut(meta.description) && live.description && !isCut(live.description)
  return {
    ...meta,
    description: better ? live.description : meta.description,
    imdbRating: meta.imdbRating ?? live.imdbRating,
  }
}
