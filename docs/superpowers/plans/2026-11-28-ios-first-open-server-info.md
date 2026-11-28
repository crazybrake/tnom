# iOS first chat entry and server details

## requirements and cause

- animate the first chat opened from the initial phone list. the layout
  showed a list with no selected chat, but navigation kept its default Chat
  mode. the first tap therefore skipped the List-to-Chat transition.
- show the full chat server endpoint on its own wrapping line. the old row
  put the server name and invitation status side by side and truncated the
  name. distinguish a missing invitation limit from no invitation access. a
  missing limit means no successful balance result is cached; it does not
  mean zero invitations.

## tasks and tests

- [x] reproduce first entry without an earlier Back action in
  `first_phone_chat_open_slides_from_the_initial_list`, then align the
  phone navigation state with the initial list.
- [x] reproduce the narrow server row in
      `phone_server_address_has_its_own_wrapping_line`, then separate
      endpoint and status. cover known limit, missing limit and no access
      in `phone_server_details_distinguish_missing_limit_from_no_access`.
- [x] run GUI tests, Clippy, simulator/device builds and review; update the
  existing iPhone app in place. keep desktop presentation and Reduce
  Motion behavior.
- [x] record delivery and push.

## verification

- first-open regression failed before the fix and passed after it.
- the phone server layout regression failed before the layout change.
- GUI library: 379 passed, one ignored; GUI Clippy passed.
- review found no material issue. local links and the diff check passed;
  formatting warnings are unchanged from the baseline.
- simulator and device builds passed. code `9990ae1` was pushed, signed,
  installed over the existing iPhone app, and launched. its signature and
  embedded build ID were checked. the profile was preserved. live UI
  confirmation remains with the owner.

## scope and limits

this fixes the existing iOS server-details backlog item. no core, network,
storage or invitation policy changes are needed. release 0.1 excludes iOS,
so its scenario marks stay unchanged. the prior 421 app/terminal tests and
full branch workspace run are not repeated for these view-only changes.

## links and references

- [iOS notes](../../ios.md)
- [feature map](../../features.md)
- [backlog](../../backlog.md)
