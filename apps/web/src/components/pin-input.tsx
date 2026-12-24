import { cn } from "../lib/utils"
import { Input } from "./ui/input"

export const PIN_LENGTH = 4

/** Four digits, hidden while typed, and kept out of password managers. */
export function PinInput({
  value,
  onChange,
  label,
  placeholder,
  className,
  autoFocus,
  disabled,
}: {
  value: string
  onChange: (value: string) => void
  label: string
  placeholder?: string
  className?: string
  autoFocus?: boolean
  disabled?: boolean
}) {
  return (
    <Input
      className={cn(
        "w-32 text-center text-lg tracking-[0.5em] placeholder:text-sm placeholder:tracking-normal",
        className,
      )}
      type="password"
      inputMode="numeric"
      autoComplete="off"
      data-1p-ignore
      data-lpignore="true"
      aria-label={label}
      placeholder={placeholder}
      maxLength={PIN_LENGTH}
      autoFocus={autoFocus}
      disabled={disabled}
      value={value}
      onChange={(event) => onChange(event.target.value.replace(/\D/g, "").slice(0, PIN_LENGTH))}
    />
  )
}

/** Asks for the parental PIN next to a change that relaxes a profile. */
export function ParentalPinField({
  value,
  onChange,
}: {
  value: string
  onChange: (value: string) => void
}) {
  return (
    <div className="flex items-center justify-between gap-4 rounded-xl border border-zinc-800 bg-zinc-900/60 p-4">
      <span className="text-sm font-medium text-zinc-200">Parental PIN</span>
      <PinInput label="Parental PIN" value={value} onChange={onChange} />
    </div>
  )
}
