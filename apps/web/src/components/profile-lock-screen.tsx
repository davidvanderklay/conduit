import { Lock } from "lucide-react"
import { useEffect, useRef, useState } from "react"
import { apiErrorMessage, type Profile } from "../lib/api"
import { markUnlocked, unlockProfile, type PinProof } from "../lib/profile-lock"
import { PIN_LENGTH, PinInput } from "./pin-input"
import { ProfileAvatar } from "./profile-switcher"
import { Button } from "./ui/button"
import { Input } from "./ui/input"

/** Stands in for the whole app until the profile's PIN is entered. */
export function ProfileLockScreen({
  profile,
  profiles,
  onSelect,
  onSignOut,
}: {
  profile: Profile
  profiles: Profile[]
  onSelect: (profileId: string) => void
  onSignOut: () => void | Promise<void>
}) {
  const [pin, setPin] = useState("")
  const [password, setPassword] = useState("")
  const [forgot, setForgot] = useState(false)
  const [pending, setPending] = useState(false)
  const [error, setError] = useState("")
  const shown = useRef(false)
  useEffect(() => {
    shown.current = true
    return () => {
      shown.current = false
    }
  }, [])

  const open = async (proof: PinProof) => {
    setPending(true)
    setError("")
    try {
      await unlockProfile(profile.id, proof)
      // An answer that comes after switching away opens nothing.
      if (shown.current) markUnlocked(profile)
    } catch (cause) {
      setError(apiErrorMessage(cause, "Could not open this profile"))
      setPin("")
      setPending(false)
    }
  }

  return (
    <main className="grid min-h-screen place-items-center bg-black px-6 py-10 text-white">
      <div className="flex w-full max-w-sm flex-col items-center text-center">
        <ProfileAvatar profile={profile} className="size-20 text-3xl" />
        <h1 className="mt-4 max-w-full truncate font-display text-xl font-semibold">
          {profile.name}
        </h1>
        {forgot ? (
          <form
            className="mt-5 w-full space-y-3"
            onSubmit={(event) => {
              event.preventDefault()
              void open({ accountPassword: password })
            }}
          >
            <Input
              type="password"
              autoComplete="current-password"
              aria-label="Account password"
              placeholder="Account password"
              autoFocus
              value={password}
              onChange={(event) => setPassword(event.target.value)}
            />
            <p className="text-xs leading-5 text-zinc-400">
              Then change the PIN in Settings. If your account has no password, log out, sign in
              again, and leave this empty.
            </p>
            <Button className="w-full" disabled={pending}>
              Open profile
            </Button>
          </form>
        ) : (
          <PinInput
            // Remounts after a wrong PIN, so the field has focus again.
            key={error ? "retry" : "first"}
            className="mt-5 h-12 w-40"
            label={`PIN for ${profile.name}`}
            placeholder="Enter PIN"
            autoFocus
            disabled={pending}
            value={pin}
            onChange={(value) => {
              setPin(value)
              if (value.length === PIN_LENGTH) void open({ currentPin: value })
            }}
          />
        )}
        <p role="alert" className="mt-3 min-h-5 text-sm text-red-400">
          {error}
        </p>
        <button
          type="button"
          className="mt-1 text-sm text-zinc-400 hover:text-white"
          onClick={() => {
            setForgot(!forgot)
            setError("")
          }}
        >
          {forgot ? "Enter PIN" : "Forgot PIN?"}
        </button>
        <div className="mt-10 flex flex-wrap justify-center gap-4">
          {profiles
            .filter(({ id }) => id !== profile.id)
            .map((other) => (
              <button
                key={other.id}
                type="button"
                className="flex w-20 flex-col items-center gap-2 text-xs text-zinc-400 hover:text-white"
                onClick={() => onSelect(other.id)}
              >
                <ProfileAvatar profile={other} className="size-12" />
                <span className="flex max-w-full items-center gap-1">
                  <span className="truncate">{other.name}</span>
                  {other.lock && <Lock className="shrink-0" size={11} aria-label="Needs a PIN" />}
                </span>
              </button>
            ))}
        </div>
        <button
          type="button"
          className="mt-8 text-sm text-zinc-500 hover:text-white"
          onClick={() => void onSignOut()}
        >
          Log out
        </button>
      </div>
    </main>
  )
}
