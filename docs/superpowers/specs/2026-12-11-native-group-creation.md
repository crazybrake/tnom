# Native group creation and server aliases

the later [server management refinement](2026-12-11-server-management.md)
changes iOS prefill to the last usable choice and introduces pinned-key
identity and guarded local removal. earlier fresh-choice rules below are
superseded for that native form.

## behavior

the owner asked to try a native full-screen group creation page with a
server choice and invitation creation. use the existing UIKit navigation
and swipe back. show a native title field and a server row. one eligible
server is preselected; multiple eligible servers require a choice. show the
alias first and the endpoint as secondary text in a full-screen server
list. preserve title and choice on failure. keep creation asynchronous.

after creation, keep the page open with invitation actions and an Open chat
button. reuse one-time group invitations and approval links. show a QR,
Copy, and Share for a generated code. display only `tnom:` plus the first
12 and last 12 payload characters separated by `...`; copy, Share, and QR
retain the complete code. also shorten existing invitation pages.

aliases belong to this device's encrypted profile. use a separate vault
record keyed by gateway ID, without changing endpoint, pin, gateway name,
self-group binding, or the stored state schema. trim aliases; blank removes
them. validate the same 64-byte safe-name rule used for group titles. edit
an alias from the server list on its own native input page.

## checks

prove alias persistence, removal, validation, unknown IDs, and unchanged
routing identity. prove ambiguous selection and failed creation keep state;
snapshot results stay tied to the creation view. check native keyboard,
server selection, alias save, short code output, complete Copy, and
portrait/landscape layout in a disposable simulator fixture. update release
scenario 5 documentation without changing its acceptance marks.

## links and references

- [model](../../model.md)
- [iOS](../../ios.md)
