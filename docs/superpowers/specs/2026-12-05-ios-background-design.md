# iOS background checks without APNs

## agreed behavior

owner approval: 2026-12-05, implement in a separate worktree. use optional
background refresh and local notifications instead of APNs. keep the
unlocked encrypted profile in process memory. hide the interface while
inactive and require authentication before revealing it. a terminated
process needs a normal profile unlock; background launch must not open a
profile or show authentication.

## approach

use BGAppRefreshTask and the existing worker. pause networking between
permitted runtime windows and cancel it when a window expires. keep the
vault open only when the option is enabled. the existing
close-on-background path remains the default. a refresh request has no
app-imposed start delay (`earliestBeginDate = nil`); iOS chooses whether
and when to run it. the owner requested removal of the initial 15-minute
delay on 2026-12-05. the 20-second runtime limit remains. foreground return
resumes normal sync.

an alternative that closes the vault would need separate background
credentials. APNs would need a relay and Apple provider credentials.
neither is part of this change.

## privacy and controls

Notifications in iOS Settings is off by default. enabling explains retained
keys and delayed delivery, then asks for local notification permission. off
means no request, scheduling, or notification delivery. alerts contain only
"New messages", with a fixed identifier and no userInfo. detect newly
observed unread incoming text, suppress repeats and outgoing messages, and
do not mark messages read while the interface is hidden.

owner follow-up on 2026-12-05: also show an icon badge. it counts distinct
unread incoming messages, with the same exclusions as alerts. update after
sync and reading, clear at zero and on disable, and keep the last known
value while the profile is closed. request badge permission only with the
notification opt-in. the badge exposes the unread count to iOS and people
who see the icon. updates reuse the existing host poll.

the retained screen uses device authentication (Face ID or device
passcode). cancel leaves the cover in place, with retry and close-profile
actions. closing returns to the existing profile password flow. this screen
gate does not erase vault keys. use device file protection available after
the first unlock for encrypted profile files while retention is enabled;
otherwise a locked phone cannot persist sync results. no password or vault
key is newly stored.

## verification and limits

unit tests cover notification baselines, repeated messages, disablement,
foreground suppression, and session pause/resume without vault closure.
compile the UIKit host and build the simulator app. verify native lifecycle
and authentication where a simulator permits it. record real scheduling and
locked physical-device delivery as pending until observed. iOS remains
outside release 0.1; no release scenario marks change.

## links and references

- [iOS client](../../ios.md)
- [implementation plan](../plans/2026-12-05-ios-background.md)
