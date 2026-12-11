# Equal servers for new chats

the later [server management refinement](2026-12-11-server-management.md)
changes iOS prefill to the last usable choice and introduces pinned-key
identity and guarded local removal. earlier fresh-choice rules below are
superseded for that native form.

## approved behavior

the owner approved explicit per-operation server selection on 2026-12-11:
all servers are equal. there is no preferred server. this includes groups,
new direct contact codes, and invitations with server access. with several
eligible servers, no server is preselected. with one, show it directly.
access received through a server invitation must permit creation there,
even when the device self-group log lives elsewhere.

## implementation

expose per-gateway creation access in the runtime snapshot, including an
enrollment with no registration yet. derive profile-wide access from any
gateway. add `create_group_on` and use explicit gateway IDs through GUI,
actions, and worker commands for all new-chat forms. implicit core APIs may
use exactly one eligible server and otherwise require a choice.

the shared form shows server name, endpoint, availability, and why creation
is blocked. the current request keeps its server ID across updates; a
removed server is not replaced silently. a new form starts a new choice.
creation is asynchronous. keep the group title and selection until success
so that failure permits retry. disable duplicate submissions. closing the
form does not reopen it when the old request finishes.

the terminal accepts `/group --server ID TITLE`,
`/contact --server ID NAME`, and `/contact access --server ID NAME`.
without that option, only one eligible server can be used. existing-chat
invitations remain bound to their chat. stored self-group server bindings
and their device-link/history paths remain intact; they grant no default
for new chats. no storage or wire format changes are needed.

## checks

prove explicit creation on a second server without requests to the first, a
server invitation creates access without an existing chat, ambiguous
implicit creation fails before network activity, and unknown/no-access
selections fail. cover GUI phone and desktop, keyboard Return, offline
retry, no selection with multiple servers, single-server display, removed
selection, and generation-safe completion. cover terminal parsing and
per-gateway invitation budget. release scenarios 3 and 5 are affected; the
release scope and live marks stay unchanged.

## links and references

- [server model](../../model.md#servers)
- [model](../../model.md)
