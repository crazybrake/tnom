# chat list recency and iOS chat entry

## scope

- order the GUI chat list and navigation shortcuts by the most recent
  message timestamp. put empty chats last and retain the snapshot order
  when timestamps match. group events do not affect the order.
- on iOS, slide the chat in from the right above the list. keep the
  existing back swipe and respect Reduce Motion.
- release 0.1 chat scenarios 4 and 5 gain the macOS list order. iOS
  remains outside that release.

## checks

- test new messages, empty chats, timestamp ties, and group events in
  the list model.
- test a phone row selection while the list is still drawn, then check
  layout after the transition ends. test Reduce Motion.
- run the chat list model and shell suites. build and install on the
  phone for a check of the animation and list order.

## result

six list model tests and 54 shell tests passed. the iOS build passed
and the update installed. the owner confirmed the chat entry animation
and confirmed that a chat moves to the top after a new message.
the reported text-search issue is tracked separately.

## links and references

- [iOS client](../../ios.md)
- [release](../../release.md)
