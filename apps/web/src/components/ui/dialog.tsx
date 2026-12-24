import { useEffect, type ReactNode } from "react"
import { createPortal } from "react-dom"
import { X } from "lucide-react"

/** A small window over the page. Escape and a press outside close it unless `busy`. */
export function Dialog({
  title,
  busy = false,
  onClose,
  children,
}: {
  title: string
  busy?: boolean
  onClose: () => void
  children: ReactNode
}) {
  useEffect(() => {
    const dismiss = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !busy) onClose()
    }
    window.addEventListener("keydown", dismiss)
    return () => window.removeEventListener("keydown", dismiss)
  }, [busy, onClose])

  return createPortal(
    <div
      className="fixed inset-0 z-[110] grid place-items-center overflow-y-auto bg-black/75 p-4"
      onPointerDown={(event) => {
        if (event.target === event.currentTarget && !busy) onClose()
      }}
    >
      <div
        className="w-full max-w-lg rounded-2xl border border-zinc-800 bg-zinc-950 p-5 text-left text-white sm:p-6"
        role="dialog"
        aria-modal="true"
        aria-label={title}
      >
        <div className="mb-4 flex items-start justify-between gap-4">
          <h2 className="min-w-0 font-display text-lg font-semibold">{title}</h2>
          <button
            type="button"
            className="grid size-8 shrink-0 place-items-center rounded-lg text-zinc-400 hover:bg-zinc-900 hover:text-white"
            aria-label="Close"
            disabled={busy}
            onClick={onClose}
          >
            <X size={17} />
          </button>
        </div>
        {children}
      </div>
    </div>,
    document.body,
  )
}
