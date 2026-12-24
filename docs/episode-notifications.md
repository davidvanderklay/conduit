# New episode notifications

The app for Android phones and tablets, iPhone, and iPad can tell you when a show
in your library has a new episode. Turn on **New episodes** in **Settings >
Content & discovery**. It is off by default, and the system asks for permission
when you turn it on. If you refused, the same page has a link to the system
settings.

Tapping a notification opens the show. Several episodes of one show on the same
day share a notification, which arrives when the last one is out. Episodes that you already watched are left out.

## The phone schedules them itself

There is no push server. Your add-ons give the release dates, and the phone
schedules a notification for each one, so they also arrive when the app is closed.

The catch is that a new or changed date only counts once you open the app. It asks
your add-ons again when their last answer is more than 12 hours old. Until then,
the notification for a delayed episode still arrives on the old date.

iOS keeps 64 scheduled notifications for an app, so only the 64 soonest are
scheduled there. Opening the app adds the next ones.

## When they arrive

- With an exact release time, at that time.
- With only a date, on that day at 9:00, or at 08:00 UTC if that is later where you
  are. That is midnight in Los Angeles, when many streaming services publish.
- Never between 22:00 and 9:00. Those wait until 9:00, also when the phone was off.

Android can deliver them up to about an hour late to save battery.

## Profiles

Notifications are for the profile that is open on the device. Switching to another
profile, signing out, or turning the setting off removes them, including those
already on screen.

A profile that opens with a [PIN](profile-pins.md) gets "New episodes" without the
name of a show, one for all releases of a day. Tapping it asks for the PIN first,
and opens the calendar when several shows had a release. A PIN set on another
device counts here after the app has connected to the server again.

A profile with an [age limit](age-limits.md) gets no notifications for shows that
the limit hides.
