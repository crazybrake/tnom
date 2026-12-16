# compact iOS connection status

## approved behavior

the owner selected this direction on 2026-12-16 for review items 11, 31,
and 32: no permanent status row. when disconnected, the header says
"Connecting…", never "Reconnecting…". tapping the status opens details.

keep the list indicator beside Chats and before the action button. keep one
subtitle slot below the chat title, with no additional connection row. a
healthy chat keeps its normal subtitle even if another server fails. the
list represents the whole profile. a failed or pending connection uses the
same compact Connecting label, including Tor startup and retry waits; full
reasons and Tor progress remain in Status. retain the history-progress
presentation, but remove the phone's server-count summary strip. keep the
existing online indicator on recovery.

## approaches

the owner rejected a permanent extra status row. the selected approach
reuses the header's existing space, avoiding duplicate indicators and
layout movement. keep one subtitle line and one indicator slot across
attempt, retry, and recovery. respect system text sizes and reduced motion.

## boundaries

this changes iOS presentation only. network attempts, cancellation,
foreground generations, and per-server health remain unchanged. preserve
macOS and terminal status and history semantics. changing a chat title
still opens Info; tapping its connection label opens Status instead. status
remains reachable with the keyboard through the existing shortcut.

## verification

check failed and active attempts, Tor, foreground refresh, recovery,
mixed-server health, narrow headers, large system text, reduced motion, and
clicks on both header indicators. assert stable header/feed bounds through
retry transitions and absence of the phone server-count strip. the work
changes the presentation of release scenario 11, not its marks; history
scenario 9 retains its existing progress and completion behavior.

## links and references

- [implementation plan](../plans/2026-12-16-ios-compact-status.md)
- [reported defects](../../../BUGS.md#ios-live-review-of-2026-12-16)
