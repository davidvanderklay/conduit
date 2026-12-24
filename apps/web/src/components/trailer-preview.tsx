import { useEffect, useRef, useState } from "react"
import { createPortal } from "react-dom"
import { trailerBox, type Box } from "../lib/trailers"

const PLAYER = "https://www.youtube-nocookie.com"
const PLAYING = 1
const REST_MS = 900
/** Long enough to move from the poster to the trailer. */
const LEAVE_MS = 200

/**
 * Plays a poster's trailer, muted, once the pointer rests on it. A poster names its trailer in
 * `data-trailer`. Off unless the setting puts `poster-trailers` on the page.
 */
export function TrailerPreview() {
  const [shown, setShown] = useState<{ id: string; box: Box }>()
  const card = useRef<HTMLDivElement>(null)
  useEffect(() => {
    let over: Element | null = null
    let playing: Element | null = null
    let opening: number | undefined
    let closing: number | undefined
    const hide = () => {
      playing = null
      setShown(undefined)
    }
    const close = () => {
      window.clearTimeout(opening)
      window.clearTimeout(closing)
      hide()
    }
    const move = (event: PointerEvent) => {
      if (event.pointerType !== "mouse" || !(event.target instanceof Element)) return
      const poster = card.current?.contains(event.target)
        ? playing
        : event.target.closest("[data-trailer]")
      if (poster === over) return
      over = poster
      window.clearTimeout(opening)
      window.clearTimeout(closing)
      if (playing && poster !== playing) closing = window.setTimeout(hide, LEAVE_MS)
      if (!poster || poster === playing) return
      if (!document.documentElement.classList.contains("poster-trailers")) return
      opening = window.setTimeout(() => {
        const id = poster.getAttribute("data-trailer")
        const screen = { width: window.innerWidth, height: window.innerHeight }
        const box = trailerBox(poster.getBoundingClientRect(), screen)
        if (!id || !box || !poster.isConnected) return
        playing = poster
        setShown({ id, box })
      }, REST_MS)
    }
    const leave = () => {
      over = null
      close()
    }
    document.addEventListener("pointerover", move)
    document.documentElement.addEventListener("pointerleave", leave)
    // A press or a key opens the title, and scrolling moves the poster away.
    document.addEventListener("pointerdown", close)
    document.addEventListener("keydown", close)
    document.addEventListener("scroll", close, { capture: true, passive: true })
    return () => {
      document.removeEventListener("pointerover", move)
      document.documentElement.removeEventListener("pointerleave", leave)
      document.removeEventListener("pointerdown", close)
      document.removeEventListener("keydown", close)
      document.removeEventListener("scroll", close, { capture: true })
      window.clearTimeout(opening)
      window.clearTimeout(closing)
    }
  }, [])
  if (!shown) return null
  return createPortal(
    <div ref={card}>
      <Trailer key={shown.id} id={shown.id} box={shown.box} />
    </div>,
    document.body,
  )
}

/** YouTube's own player. It stays out of sight until it plays, so a trailer that cannot play never shows. */
function Trailer({ id, box }: { id: string; box: Box }) {
  const frame = useRef<HTMLIFrameElement>(null)
  const [plays, setPlays] = useState(false)
  useEffect(() => {
    const listen = (event: MessageEvent) => {
      if (event.origin !== PLAYER || event.source !== frame.current?.contentWindow) return
      if (playerState(event.data) === PLAYING) setPlays(true)
    }
    window.addEventListener("message", listen)
    return () => window.removeEventListener("message", listen)
  }, [])
  return (
    <iframe
      ref={frame}
      className="fixed z-40 rounded-xl border border-zinc-800 bg-black shadow-2xl"
      style={{ ...box, visibility: plays ? "visible" : "hidden" }}
      src={`${PLAYER}/embed/${id}?autoplay=1&mute=1&controls=0&playsinline=1&rel=0&enablejsapi=1`}
      title="Trailer"
      tabIndex={-1}
      allow="autoplay; encrypted-media; fullscreen"
      // The player refuses to start when it cannot tell which site it is on.
      referrerPolicy="strict-origin-when-cross-origin"
      onLoad={() =>
        frame.current?.contentWindow?.postMessage(JSON.stringify({ event: "listening" }), PLAYER)
      }
    />
  )
}

/** The state in a message from the player, if it has one. */
function playerState(data: unknown): number | undefined {
  try {
    const { info } = JSON.parse(String(data)) as { info?: number | { playerState?: number } }
    return typeof info === "object" ? info?.playerState : info
  } catch {
    return undefined
  }
}
