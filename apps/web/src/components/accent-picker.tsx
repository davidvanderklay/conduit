import { Check } from "lucide-react"
import { accents, type Accent } from "../lib/preferences"

export function AccentPicker({
  value,
  onChange,
}: {
  value: Accent
  onChange: (accent: Accent) => void
}) {
  return (
    <div className="flex gap-3" role="radiogroup" aria-label="Accent color">
      {(Object.keys(accents) as Accent[]).map((accent) => (
        <label key={accent} title={accents[accent]} className="cursor-pointer">
          <input
            className="peer sr-only"
            type="radio"
            name="accent"
            aria-label={accents[accent]}
            checked={accent === value}
            onChange={() => onChange(accent)}
          />
          <span
            data-accent={accent}
            className="grid size-7 place-items-center rounded-full bg-amber-400 text-zinc-950 peer-focus-visible:ring-2 peer-focus-visible:ring-white"
          >
            {accent === value && <Check size={16} strokeWidth={3} />}
          </span>
        </label>
      ))}
    </div>
  )
}
