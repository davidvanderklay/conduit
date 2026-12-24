# Profile PINs

A PIN keeps people in your household out of a profile that is not theirs. There
are two kinds, both four digits and both optional:

- A **profile PIN** is asked for when that profile opens.
- The **parental PIN** belongs to the household. It opens every profile, and it
  locks every profile that is not marked as a kids profile. With a parental PIN
  set, it also takes that PIN to change whether a profile is for kids, to add a
  profile that is not, or to change any PIN.

Set both in the profile editor, under **Settings**, on any client. An app asks
for the PIN after it starts, after you switch to another profile and back, and
after the PIN changes. On the web that means once per browser tab. An app that is
already open may not notice a PIN set on another device until you switch profiles
or start it again.

The kids setting labels a profile. It does not hide any titles yet.

## Forgotten PIN

Choose **Forgot PIN?** on the lock screen or in the PIN settings and enter the
password of the account that owns the household. Someone who only knows the PIN
cannot do this, and other members of the household cannot either.

If the account has no password because it signs in with Google or another
provider, sign out, sign in again, and use **Forgot PIN?** with the password
left empty within 10 minutes.

## Too many wrong PINs

After five wrong PINs the server refuses every PIN in the household for up to 15
minutes. The account password still works, and has its own limit of five.

## Without a connection

Android, Android TV, and iOS can open a saved profile offline. A locked profile
opens offline only with the PIN that last opened it, or was last set for it, on
that device. The app keeps a salted hash of that PIN in the device's encrypted
storage. After five wrong offline PINs it deletes the hash, and the profile
needs the server again.

A device that has been offline since a PIN was set or changed does not know
about the change until it reconnects.

## What a PIN protects against

A PIN is a gate between people who share a signed-in app. It is not a second
account password:

- The server checks PINs, limits guesses, and refuses changes to PINs and kids
  profiles without one. It stores only a slow salted hash and never sends it to
  an app.
- The server does not check the PIN on every request. Someone who can use the
  signed-in session outside the app, for example with the browser's developer
  tools, can still read a locked profile's library and history.
- Apps from before PINs existed ignore them. Update every device in the
  household.
- Signing out is always possible from the lock screen, and signing in again
  still asks for the PIN.

To keep somebody out completely, give them their own account.

PINs are never part of a [profile export](portable-profile-format.md), and an
import cannot change the kids setting while the household has a parental PIN.

## API

`GET /v1/bootstrap` reports `hasParentalPin` for each household, and `hasPin`
and `lock` for each profile. `lock` is `null` when the profile opens without a
PIN. Otherwise it is an opaque value that changes whenever a PIN that opens the
profile does. A server that leaves out `hasParentalPin` has no PINs.

- `POST /v1/profiles/:profileId/unlock` answers 204 when the proof is right.
- `PUT /v1/profiles/:profileId/pin` and
  `PUT /v1/households/:householdId/parental-pin` take `{"pin": "1234"}`, or
  `{"pin": null}` to remove it, and return the household.
- `POST /v1/households/:householdId/profiles` and
  `PATCH /v1/profiles/:profileId` take the same proof when they need one.

The proof is `currentPin` or `accountPassword` in the request body. A wrong one
answers 403, and too many answer 429.
