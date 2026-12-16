# iOS menu action corrections

## owner requirements

review items 34 and 36 of 2026-12-16 request that group actions follow
permissions without forbidden-action explanations, and Saved messages stop
offering Delete for all. these are bounded corrections within the
owner-selected menu/action stage; anchored menu presentation is separate.

## behavior

show the shared group title as metadata to non-owners, with no edit
accessory or permission reason. keep the owner's title action and permitted
admin invitations. keep core permission rechecks so stale pages cannot
perform an unauthorized action.

a true saved note uses Delete in the iOS context menu and confirmation.
explain that removal applies to Saved messages on the person's own devices.
the synchronized delete operation is unchanged. a normal chat named Saved
messages keeps its ordinary label and permissions. the saved flag, not the
title, selects the presentation.

## approach and constraints

reuse the existing metadata row with code 0. use native menu kind 4 for
saved notes, retaining the existing C ABI layout and payload fields. keep
the message preview path for kind 4 and the chat/member preview path for
kinds 1 to 3. a shared wording helper supplies the GPUI fallback and
confirmation. desktop and terminal presentation stays unchanged.

## verification

check non-owner metadata, forbidden/stale commands, permitted admin
invites, saved identity versus an ordinary chat name, synchronized delete
action retention, and native menu labels and previews. this changes iOS
presentation in release scenarios 4 and 5, not their acceptance marks.

## links and references

- [plan](../plans/2026-12-16-ios-menu-action-corrections.md)
