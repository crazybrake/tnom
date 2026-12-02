# access Accept failure diagnostics

## goal and design

the owner reports that Accept beside an incoming access ask fails on an
iPhone with the generic connection message, while chat messages work. the
failed live operation is not known. preserve this defect as open.

keep the access protocol, rights, retry rules, and storage unchanged. add
typed error context at the request read, invitation check, grant creation,
and server creation boundaries. show fixed safe text only when there is no
known core or server problem. never display a raw error, endpoint,
credential, or message. a closed request must not blame the connection.

this is a diagnostic correction, not proof that the live grant is fixed.
release scenario 6 uses the shared path; its live mark stays unchanged.

## implementation

- [x] reproduce the misleading closed-request message in the worker test.
- [x] reproduce transport failures at balance, Issue, and MakeRight.
- [x] add typed context in the existing asks module and worker mapping.
- [x] run asks unit tests, worker unit tests, and the access evidence file.
- [x] update README, feature map, iOS guide, and the live defect report.
- [x] build the iOS client and install in place on the affected phone.
- [ ] identify the live cause from the phone's new failure message.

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
run was repeated for this diagnostic correction. the live iPhone cause is
unknown.

caller checks also passed: 129 app-state tests and 5 session unit tests.
the review corrected a misleading retry instruction for a persisted grant
and added safe context for failure to refresh after an answer was saved.
the diagnostic build was installed on the affected phone without launching
or removing its profile. the owner still needs to repeat Accept.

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

## links and references

- [live defect](../../../BUGS.md)
- [feature map](../../features.md#screens-to-ask-for-access-and-to-give-it)
- [iOS guide](../../ios.md)
