# iOS pending direct-chat verification

## requirement and cause

the owner clarified that Verify becomes available after the inviter returns
to the app. this is the direct-chat key exchange, not a missing
verification action. the inviter must process the join request while the
profile is unlocked. iOS locks the profile in the background. selecting a
chat is not required: sync handles all chats while the app is active.

the UI must explain the wait instead of making Verify disappear without a
reason. show a persistent message asking the other person to open the app.
in phone Info, keep Verify visible but disabled during setup, with the same
explanation. enable it when a ready snapshot arrives.

## tasks and checks

- [x] reproduce missing pending guidance with
  `phone_pending_verify_explains_wait_and_enables_after_connection`.
- [x] update the pending banner and phone Info. preserve the existing
  verification checks and hide expired-chat verification as before.
- [ ] run GUI library tests, GUI Clippy, review, and simulator/device
      builds. update the development phones without changing their
      profiles.
- [ ] record delivery and push.

## verification

- the focused regression failed before the change and passed afterward.
- GUI library: 380 passed, one ignored; GUI Clippy and simulator build
  passed. review found no material issue.
- local links and the diff check passed. formatting warnings are unchanged
  from the baseline. physical-device delivery is next.

## limits

no protocol, core, network scheduling, or background mode changes. app and
terminal tests and the full workspace are not repeated for this GUI-only
change. the native input suite is also unchanged. iOS remains outside
release 0.1.

## links and references

- [iOS notes](../../ios.md)
- [feature map](../../features.md)
