# iOS edge back

## scope

a rightward swipe from the left edge returns one step through the phone
navigation. close the top menu, sheet, or search first, then Info, then
the chat. use the existing dismissal actions. ignore the gesture on the
chat list when nothing is open and while the profile is locked.
iOS is outside release 0.1.

## implementation and checks

- add a GPUI view test for sheet, Info, chat, and list navigation.
- use UIKit's edge recognizer to handle direction and touch cancellation.
  route the recognized swipe to the active Root and Shell.
- run the shell tests and build the iOS client. check the installed
  build for navigation, aborted gestures, and scrolling on the phone.

## gesture follow-up

the owner confirmed back navigation on the first installed build. the
swipe had to start at the physical edge and gave no animated transition.
use a UIKit pan that starts within the first 36 points of the usable
view or its left safe-area inset. require horizontal movement and
commit on release. animate the resulting screen after release and
respect Reduce Motion. on the phone, check the wider start area, the
slide, and ordinary vertical scrolling near the edge. the follow-up
device build passed, and the update installed and launched. the gesture
and animation were then checked by the owner. the wider start worked,
but the screen moved only after release.

the next update moves the current view with the pan while it is held.
release completes the outgoing slide or restores the view on
cancellation. only a completed slide invokes back navigation. the
destination appears once the slide completes; while dragging the area
at the left shows the window background. Reduce Motion skips the
movement. the owner confirmed the drag but reported that the white
background was visible in place of the destination.

render the actual chat list behind the dragged chat. for Info, move
only the Info layer so the chat underneath is visible. keep the
navigation state intact until the swipe completes. menus, sheets, and
search close on release. all 53 shell tests passed, including preview
bounds and cancellation. the device build installed and launched.
the owner confirmed that the previous screen is visible during the
swipe on the installed app. the lock-screen biometric check is pending.

## biometric lifecycle

allow a new Keychain read only while the scene is active and protected
data is available. invalidate the context on scene background or
protected-data loss. the system may make the scene temporarily inactive
during a legitimate prompt, so simple inactivity blocks new reads.
test rejection of an inactive read in the UIKit host. on the phone,
check foreground unlock and lock the screen with a prompt pending.
the owner saw periodic Face ID activity on the system lock screen.
there is no evidence that the application caused every occurrence.

## verification

the 52 shell tests passed, including the edge-back navigation test. all
four UIKit host tests passed, including rejection of an inactive Keychain
read. the iOS device build passed. the UIKit host does not exercise the
edge gesture or a real Face ID prompt; those need an installed-app check.

## links and references

- [iOS client](../../ios.md)
- [iOS design](../specs/2026-11-14-ios-client-design.md)
