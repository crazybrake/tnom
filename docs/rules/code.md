# coding style

1. keep each source line at most 75 characters long.
1. keep each comment block at most three lines long.
1. as an exception, a comment directly before a function may use up to ten
   lines when the function needs that explanation.

## layout geometry

compare rectangle edges to test containment of floating-point layout
bounds. do not require `rect.intersect(viewport) == rect`: reconstructing
the intersection can round an unchanged width or height and reject a fully
visible control. cover fractional origins and clipped sources in tests.
exact equality remains useful for unchanged cached snapshots that do not
reconstruct geometry.

## waits and locks

these rules hold now:

1. the UI thread of `tnom` and `tnom-gui` never waits for the network, the
   disk, or a lock that the worker holds. it sends a command to the worker
   and draws the result when it comes. one exception: at quit, a client
   waits a bounded time for the worker to stop (`QUIT_LIMIT`), so that the
   drafts and the read markers go out.
1. hold a lock only for work in memory. do not hold a lock across a network
   call, a disk write, or a call that takes another lock.
1. each network call has a timeout. a peer that does not answer costs the
   time of the timeout, not a hang.
1. do not wait with `sleep` for a state to change. wait for an event: a
   channel, a notice, or a reply. a test waits for a condition with a
   deadline, not for a fixed time.

in async code (the server `tnomd`; the clients keep a synchronous core on a
worker thread), no operation blocks:

1. network, disk, and timers use the async runtime. async code does not
   call `std::net`, `std::fs`, `std::thread::sleep`, or a blocking lock.
1. a call that has no async form (a library that only blocks, a long
   computation) runs on the blocking pool of the runtime, not on an async
   task.
1. do not hold a lock guard across an `.await`. end the guard first, or use
   an async lock when the wait is part of the design.
1. a new blocking call in async code is a defect. a review rejects it.

## links and references

- [project instructions](../../AGENTS.md)
