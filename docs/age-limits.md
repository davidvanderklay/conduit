# Age limits

An age limit hides movies and shows that are rated for older viewers. Each
profile has its own, under **Age limit** in the profile editor:

| Limit | Shows titles rated up to |
| --- | --- |
| No limit | Everything |
| All ages | G, TV-G |
| Older kids | PG, TV-PG |
| Teens | PG-13, TV-14 |

A kids profile always has a limit. It starts with **Older kids**, and so does a
kids profile from before age limits existed.

## The server needs a TMDB token

Ratings come from [TMDB](integrations.md#tmdb), because add-ons do not send them.
On a server without a TMDB token the profile editor says that age limits are not
available, and every profile shows all titles, kids profiles too. A limit that
was chosen earlier is kept and works again once the token is back.

## What it hides

With a limit, a title is left out of Home and its banner, Discover, search, the library,
Continue Watching, watch history, the calendar, and
[new episode notifications](episode-notifications.md) when it is rated above the
limit or has no known rating. That includes titles without an IMDb or TMDB id,
such as most channels. Opening such a title some other way, for example from the
queue or a watch party, shows a message instead.

Discover stops after a few pages in which nothing fits, and offers to look
further.

Ratings from other countries are compared by the age they stand for: FSK 12 fits
**Teens**, FSK 16 does not. A show has one rating for all of its episodes.

## When a rating is missing

| What happens | What a profile with a limit sees |
| --- | --- |
| The server has no TMDB token | **Everything.** Age limits are off for all profiles, and the profile editor says so. |
| TMDB has no rating for a title | The title stays hidden, and does not open from the queue or a watch party. |
| TMDB is slow | Titles stay hidden until their rating arrives. |
| TMDB is down, or rejects the server's token | Titles that were not checked before stay hidden, so lists can be empty. Once TMDB answers again, they return when the app checks again, for example after you leave it and come back. |

A title that was checked before keeps its rating while TMDB is down, because the
server saves the answers. Android, Android TV, and iOS also remember which titles
were allowed, so those stay visible offline.

A [download](mobile-development.md) keeps its rating on the device. Offline, the
profile's current limit is held against that rating, so a title that fits still
plays, and one above a lowered limit is hidden. A download without a known rating
stays hidden until the server can be asked, unless the profile was allowed to see
the title under the same limit before.

## Who can change it

Anyone in the household, unless it has a
[parental PIN](profile-pins.md). Then changing a limit, turning the kids setting
on or off, and adding a profile all take that PIN. The parental PIN also locks
profiles without a limit, so that nobody can switch to one of those instead.

## What it does not do

The apps do the hiding, not the server. Someone who can use the signed-in session
outside the app can still see everything, and apps from before age limits existed
ignore them. Update every device in the household.

The queue and the names in a watch party are not filtered, and neither is an
add-on's own page or a video link opened outside Conduit.

A limit is not part of a [profile export](portable-profile-format.md). A kids
profile gets the kids limit wherever it is imported.

## API

`GET /v1/bootstrap` reports `tmdbEnabled`, and `ratingLimit` for each profile: the
oldest age the profile may see titles for, or `null` without a limit. A server
that leaves out `ratingLimit` has no age limits.

`POST /v1/households/:householdId/profiles` and `PATCH /v1/profiles/:profileId`
take `ratingLimit` as `6`, `10`, `14`, or `null`. For a kids profile `null` means
the default, 10.
