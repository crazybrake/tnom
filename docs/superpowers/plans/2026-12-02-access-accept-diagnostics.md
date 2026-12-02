# server access answers and feedback

## goal and design

the owner reports that Accept beside an incoming access ask fails on an
iPhone with the generic connection message, while chat messages work. the
diagnostic build localized the failure to invitation balance. the TLS reply
validator omitted InviteState; the transport fix and chat feedback changes
below are implemented. the owner confirmed Accept on the granting iPhone;
recipient access still needs a live check.

keep the access protocol, rights, retry rules, and storage unchanged. add
typed error context at the request read, invitation check, grant creation,
and server creation boundaries. show fixed safe text only when there is no
known core or server problem. never display a raw error, endpoint,
credential, or message. a closed request must not blame the connection.

automated transport and GUI regressions verify the implementation; they do
not replace the owner's final check of the live grant. release scenario 6
uses the shared path; its live mark stays unchanged.

## implementation

- [x] reproduce the misleading closed-request message in the worker test.
- [x] reproduce transport failures at balance, Issue, and MakeRight.
- [x] add typed context in the existing asks module and worker mapping.
- [x] run asks unit tests, worker unit tests, and the access evidence file.
- [x] update README, feature map, iOS guide, and the live defect report.
- [x] build the iOS client and install in place on the affected phone.
- [x] locate the balance failure and add the valid InviteState reply pair.
- [x] show pending requests and scope and dismiss access errors.
- [x] repeat Accept on the granting iPhone with the final phone build.
- [ ] confirm that the recipient received working server access.

## evidence

the closed-request worker test failed with the generic connection message
before the change and passed after it. injected transport failures at the
balance, Issue, and MakeRight boundaries now have safe messages. the test
also proves that a saved grant completes automatically after recovery,
without a second Accept. known budget and registration errors keep their
original type and text. a failed view refresh after a successful answer
says that the answer was saved.

checks: 10 asks unit tests, 33 worker unit tests, and all 97 access
evidence tests passed. the worker run needed local TCP permission. the
unsigned physical-device iOS build passed. no full workspace or coverage
run was repeated for the initial diagnostic correction.

caller checks also passed: 129 app-state tests and 5 session unit tests.
the review corrected a misleading retry instruction for a persisted grant
and added safe context for failure to refresh after an answer was saved.
the diagnostic build was installed on the affected phone without launching
or removing its profile. its next message located the balance failure.

tests:
`worker::tests::a_closed_access_request_does_not_blame_the_connection`,
`worker::tests` in `im-app`; `client::asks::tests` in `im-core`; the
`access` integration test file in `im-evidence`.

## located failure and transport fix

the owner repeated Accept on the diagnostic iPhone build and reported
"Could not check the invitation balance; try again". the transport
whitelist omitted the valid `InviteState` request/reply pair. the new real
TLS test failed with `response kind mismatch` before the fix and passed
after it. core evidence tests use in-process mailboxes and did not cover
that check.

the fix adds only that exact pair. a second test keeps Balance and
InviteState replies from being interchanged. single and batched requests
are covered. all 20 active TLS tests and 7 transport unit tests passed; the
loopback timing benchmark stayed ignored. the physical iPhone recheck of
the fixed transport is pending. release scenario 6 gains this transport
coverage; its live mark is unchanged.

## chat-list and error feedback

owner reports on 2026-12-02 added two defects: access asks were absent from
the chat list, and one access error appeared in each chat indefinitely.

the chat-row model now shows "N access request(s)" for open incoming asks,
independent of message unread counts. the count ends with the ask.
`AccessAnswerFailed` carries the original `ChatId` through the worker even
if the view navigates before the result. local guard failures use the same
scope. GUI composer, Info, and terminal projections use that scope. the
composer has Dismiss; retry clears the old error. the shared latest-notice
semantics stay unchanged: other action results may replace it. no per-chat
error history or persistence is added.

model and GUI scope tests were RED before these changes, then GREEN. state
tests cover a delayed result after navigation, Dismiss, and retry. a GPUI
view test clicks the real Dismiss button at a 390 px phone width, checks
its 44 px minimum height, and confirms the error row disappears. the
terminal screen regression was also RED, then corrected to use the same
scope in the status line and forms.

checks: 260 app tests, 391 GUI tests, and 169 terminal tests passed; one
GUI test stayed ignored. the simulator and physical-device builds passed.
the simulator launched to its first-start screen; no real server access
exchange was performed there. the 390 px control check used the GPUI view
fixture, not a UIKit account session. the final signed build was installed
in place on the affected phone, without launching or removing its profile.
the owner confirmed Accept on the granting iPhone on 2026-12-02, using the
installed source at `acaee34`. the recipient has not yet been checked; the
full access exchange remains unconfirmed. no full workspace or coverage run
was repeated for these bounded feedback changes. protocol and encrypted
storage are unchanged.

## links and references

- [live defect](../../../BUGS.md)
- [feature map](../../features.md#screens-to-ask-for-access-and-to-give-it)
- [iOS guide](../../ios.md)
