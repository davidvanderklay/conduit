import { useQueryClient } from "@tanstack/react-query"
import { useState, type FormEvent } from "react"
import { apiErrorMessage, type Profile } from "../lib/api"
import { savePin } from "../lib/profile-lock"
import { PIN_LENGTH, PinInput } from "./pin-input"
import { Button } from "./ui/button"
import { Input } from "./ui/input"
import { Section } from "./ui/section"

/** What a change has to be proved with: nothing yet, a PIN, or only the account password. */
type Proof = "none" | "pin" | "password"

export function PinSettings({
  profile,
  activeProfileId,
  profiles,
  householdId,
  hasParentalPin,
}: {
  /** Null while a profile is being added. */
  profile: Profile | null
  activeProfileId: string
  profiles: Profile[]
  householdId: string
  hasParentalPin: boolean
}) {
  return (
    <Section className="max-w-[44rem]" title="PINs">
      <div className="divide-y divide-zinc-800">
        {profile && (
          <PinRow
            key={profile.id}
            title={`PIN for ${profile.name}`}
            description="Asked for when this profile opens."
            path={`/v1/profiles/${profile.id}/pin`}
            activeProfileId={activeProfileId}
            exists={Boolean(profile.hasPin)}
            proof={profile.hasPin || hasParentalPin ? "pin" : "none"}
            proofLabel={profile.hasPin ? "Current PIN or parental PIN" : "Parental PIN"}
          />
        )}
        <PinRow
          title="Parental PIN"
          description="Opens every profile, and locks those that are not for kids and have no age limit. Adding a profile or changing its limit takes it too."
          path={`/v1/households/${householdId}/parental-pin`}
          activeProfileId={activeProfileId}
          exists={hasParentalPin}
          proof={
            hasParentalPin ? "pin" : profiles.some(({ hasPin }) => hasPin) ? "password" : "none"
          }
          proofLabel="Current parental PIN"
        />
      </div>
    </Section>
  )
}

function PinRow({
  title,
  description,
  path,
  activeProfileId,
  exists,
  proof,
  proofLabel,
}: {
  title: string
  description: string
  path: string
  activeProfileId: string
  exists: boolean
  proof: Proof
  proofLabel: string
}) {
  const [action, setAction] = useState<"save" | "remove">()
  return (
    <div className="p-5">
      <div className="flex flex-wrap items-center gap-3">
        <div className="min-w-0 flex-1 basis-60">
          <p className="text-sm font-medium text-zinc-200">{title}</p>
          <p className="mt-1 text-xs leading-5 text-zinc-400">{description}</p>
        </div>
        {!action && (
          <div className="flex gap-2">
            <Button type="button" variant="secondary" onClick={() => setAction("save")}>
              {exists ? "Change" : "Add PIN"}
            </Button>
            {exists && (
              <Button type="button" variant="ghost" onClick={() => setAction("remove")}>
                Remove
              </Button>
            )}
          </div>
        )}
      </div>
      {action && (
        <PinForm
          path={path}
          activeProfileId={activeProfileId}
          remove={action === "remove"}
          proof={proof}
          proofLabel={proofLabel}
          onClose={() => setAction(undefined)}
        />
      )}
    </div>
  )
}

function PinForm({
  path,
  activeProfileId,
  remove,
  proof,
  proofLabel,
  onClose,
}: {
  path: string
  activeProfileId: string
  remove: boolean
  proof: Proof
  proofLabel: string
  onClose: () => void
}) {
  const queryClient = useQueryClient()
  const [pin, setPin] = useState("")
  const [currentPin, setCurrentPin] = useState("")
  const [accountPassword, setAccountPassword] = useState("")
  const [forgot, setForgot] = useState(false)
  const [pending, setPending] = useState(false)
  const [error, setError] = useState("")
  const withPassword = proof === "password" || forgot
  const withPin = proof === "pin" && !forgot
  const incomplete =
    (!remove && pin.length < PIN_LENGTH) || (withPin && currentPin.length < PIN_LENGTH)

  const submit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    setPending(true)
    setError("")
    try {
      await savePin(
        path,
        remove ? null : pin,
        withPassword ? { accountPassword } : withPin ? { currentPin } : {},
        activeProfileId,
      )
      await queryClient.invalidateQueries({ queryKey: ["bootstrap"] })
      onClose()
    } catch (cause) {
      setError(apiErrorMessage(cause, "Could not save the PIN"))
      setPending(false)
    }
  }

  return (
    <form className="mt-4 space-y-4" onSubmit={submit}>
      {withPin && (
        <label className="flex items-center justify-between gap-4 text-sm text-zinc-300">
          {proofLabel}
          <PinInput label={proofLabel} autoFocus value={currentPin} onChange={setCurrentPin} />
        </label>
      )}
      {withPassword && (
        <label className="block text-sm text-zinc-300">
          Account password
          <Input
            className="mt-2"
            type="password"
            autoComplete="current-password"
            autoFocus
            value={accountPassword}
            onChange={(event) => setAccountPassword(event.target.value)}
          />
          <span className="mt-2 block text-xs leading-5 text-zinc-400">
            If your account has no password, log out, sign in again, and leave this empty.
          </span>
        </label>
      )}
      {!remove && (
        <label className="flex items-center justify-between gap-4 text-sm text-zinc-300">
          New PIN, 4 digits
          <PinInput label="New PIN" autoFocus={proof === "none"} value={pin} onChange={setPin} />
        </label>
      )}
      {error && (
        <p role="alert" className="text-sm text-red-400">
          {error}
        </p>
      )}
      <div className="flex flex-wrap items-center gap-2">
        <Button disabled={pending || incomplete}>{remove ? "Remove PIN" : "Save PIN"}</Button>
        <Button type="button" variant="ghost" disabled={pending} onClick={onClose}>
          Cancel
        </Button>
        {proof === "pin" && (
          <button
            type="button"
            className="ml-auto text-sm text-zinc-400 hover:text-white"
            onClick={() => {
              setForgot(!forgot)
              setError("")
            }}
          >
            {forgot ? "Use PIN" : "Forgot PIN?"}
          </button>
        )}
      </div>
    </form>
  )
}
