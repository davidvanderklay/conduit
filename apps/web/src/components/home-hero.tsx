import { useState } from "react"
import { Star } from "lucide-react"
import type { CatalogItem } from "../lib/core"
import { ratingOf } from "../lib/home-hero"
import { useDarkLogo } from "../lib/logo-contrast"
import { normalizeMetaItem } from "../lib/metadata"
import { cn } from "../lib/utils"
import { LibraryToggle } from "./library-toggle"
import { Button } from "./ui/button"

/** One large title above the rows. Without `item` it holds its place while they load. */
export function HomeHero({
  item,
  profileId,
  onSelect,
}: {
  item?: CatalogItem
  profileId: string
  onSelect: (item: CatalogItem) => void
}) {
  return (
    <section className="relative -mx-4 -mt-8 h-[clamp(20rem,58vh,36rem)] sm:-mx-6 2xl:-mx-8">
      {item && <HeroTitle item={item} profileId={profileId} onSelect={onSelect} key={item.id} />}
    </section>
  )
}

function HeroTitle({
  item,
  profileId,
  onSelect,
}: {
  item: CatalogItem
  profileId: string
  onSelect: (item: CatalogItem) => void
}) {
  const meta = normalizeMetaItem(item, item)
  const [logoFailed, setLogoFailed] = useState(false)
  const darkLogo = useDarkLogo(meta.logo)
  const rating = ratingOf(meta)
  const facts = [meta.releaseInfo, meta.runtime, meta.genres?.slice(0, 2).join(", ")].filter(Boolean)
  return (
    <>
      <img
        className="absolute inset-0 h-full w-full object-cover object-[center_20%] [mask-image:linear-gradient(to_bottom,black_45%,transparent)]"
        src={meta.background}
        alt=""
        referrerPolicy="no-referrer"
      />
      <div className="absolute inset-0 bg-gradient-to-r from-black/75 via-black/30 to-transparent [mask-image:linear-gradient(to_bottom,black_60%,transparent)]" />
      <div className="absolute inset-x-4 bottom-2 max-w-xl sm:inset-x-6 2xl:inset-x-8">
        <h2 className={cn(meta.logo && !logoFailed && "sr-only", "line-clamp-2 font-display text-4xl font-semibold leading-tight tracking-tight sm:text-5xl")}>
          {meta.name}
        </h2>
        {meta.logo && !logoFailed && (
          <img
            className={cn(
              "h-20 max-w-[min(24rem,75vw)] object-contain object-left-bottom drop-shadow-[0_2px_18px_rgba(0,0,0,.7)] sm:h-28",
              darkLogo && "brightness-0 invert",
            )}
            src={meta.logo}
            alt=""
            referrerPolicy="no-referrer"
            onError={() => setLogoFailed(true)}
          />
        )}
        <div className="mt-4 flex flex-wrap items-center gap-x-4 gap-y-1 text-sm font-medium text-zinc-200">
          {facts.map((fact) => (
            <span key={fact}>{fact}</span>
          ))}
          {rating && (
            <span className="flex items-center gap-1.5 tabular-nums" title={`IMDb ${rating}`}>
              <Star className="fill-current text-zinc-300" size={13} aria-hidden="true" />
              <span className="sr-only">IMDb rating </span>
              {rating}
            </span>
          )}
        </div>
        {meta.description && (
          <p className="mt-2 line-clamp-2 text-[15px] leading-6 text-zinc-200">{meta.description}</p>
        )}
        <div className="mt-5 flex gap-2">
          <Button onClick={() => onSelect(item)}>Details</Button>
          <LibraryToggle profileId={profileId} item={item} />
        </div>
      </div>
    </>
  )
}
