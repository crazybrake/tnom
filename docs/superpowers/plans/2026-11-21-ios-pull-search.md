# pull down to search on iOS

## scope

pull down on the chat rows at the top of the list or tap Chats to expand
the filter field. a pull while scrolled moves the list. swipe up over the
field to close it. inside a chat, the magnifying glass opens a search
header with navigation between hits and an optional list of matching
messages. keep the desktop search controls. remove the shared success
notice after unlock; release scenario 10 keeps the same behavior. expand
the back-swipe start zone to the left 90 percent and require predominantly
horizontal movement to separate it from search pulls.

## checks

- use one directional UIKit pan for revealing search and route it to the
  current phone screen.
- test hidden initial fields, reveal and dismissal, list filtering, and a
  message hit as the user types in chat search.
- build and install on the phone. check both pull gestures, scrolling, and
  searching with the software keyboard.

## result

the owner confirmed the wider back swipe on the first installed build. the
owner requested a smoother list search and a distinct search mode inside
chats. the revised build passed 291 GUI tests and 116 app-state tests. the
iOS build installed and launched.

the owner confirmed that the new search works but could not see the
matching substring or total count. the follow-up retains the UTF-8 end of
each match, maps ranges through display filtering, highlights matches in
the feed and snippets, and shows the count on its own line. the device
build and update succeeded. 292 GUI and four app search tests passed.

## live query

search inside a chat as the user types. select the first match, update the
count on each move, and show stacked arrows at the bottom right. both
search headers use a cross. in the list, highlight matching title text and
count matching chats without arrows. the build installed and launched. 292
GUI and four app search tests passed, including live query, the first hit,
and both arrow directions.

the simulator check covered match highlights, the count, navigation with
the software keyboard open, and the jump to newest. the owner confirmed
that the search arrows stand out from outgoing messages and that the Newest
arrow is visible on iOS.

## links and references

- [iOS client](../../ios.md)
- [release scope](../../release.md)
