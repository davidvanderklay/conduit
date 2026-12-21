import { useEffect, useState } from "react"

const SAMPLE_WIDTH = 128
const SAMPLE_HEIGHT = 64

/**
 * Whether a title logo is too dark to read on Conduit's near-black pages. Takes RGBA bytes and ignores
 * transparent pixels. Same rule as the Android app's `analyzeLogoPixels`.
 */
export function isDarkLogo(pixels: Uint8ClampedArray): boolean {
  let total = 0
  let count = 0
  for (let index = 0; index < pixels.length; index += 4) {
    if (pixels[index + 3]! < 160) continue
    total += Math.max(pixels[index]!, pixels[index + 1]!, pixels[index + 2]!) / 255
    count++
  }
  return count >= 24 && total / count < 0.5
}

/**
 * True once the logo at `src` has been measured as dark, so callers can tint it white. Hosts that don't
 * allow cross-origin reads can't be measured; their logos keep their own colors.
 */
export function useDarkLogo(src: string | undefined): boolean {
  const [darkSrc, setDarkSrc] = useState<string>()
  useEffect(() => {
    if (!src) return
    let cancelled = false
    const image = new Image()
    image.crossOrigin = "anonymous"
    image.referrerPolicy = "no-referrer"
    image.onload = () => {
      if (cancelled) return
      const canvas = document.createElement("canvas")
      canvas.width = SAMPLE_WIDTH
      canvas.height = SAMPLE_HEIGHT
      const context = canvas.getContext("2d")
      if (!context) return
      context.drawImage(image, 0, 0, SAMPLE_WIDTH, SAMPLE_HEIGHT)
      if (isDarkLogo(context.getImageData(0, 0, SAMPLE_WIDTH, SAMPLE_HEIGHT).data)) setDarkSrc(src)
    }
    image.src = src
    return () => {
      cancelled = true
    }
  }, [src])
  return src != null && darkSrc === src
}
