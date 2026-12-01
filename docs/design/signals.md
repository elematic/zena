# Signals

Status: **Implemented** as `zena:signals` (`packages/stdlib/zena/signals.zena`),
including the `@signal` field decorator in
[Signals as class fields](#signals-as-class-fields). Computed getters
([Computed getters](#computed-getters)) remain a proposal.

## Overview

A signal is a value that records which computations read it, so that
when it changes, exactly those computations are brought up to date.

```zena
import {State, Computed, effect, batch} from 'zena:signals';

let first = new State<String>('Ada');
let last = new State<String>('Lovelace');
let full = new Computed<String>((): String => first.get() + ' ' + last.get());

effect((): void => {
  console.log(full.get());          // prints "Ada Lovelace" now
});

batch<void>((): void => {
  first.set('Grace');
  last.set('Hopper');
});                                 // prints "Grace Hopper" once
```

The semantics follow the [TC39 signals proposal][tc39]: `State`,
`Computed`, `Watcher`, `untrack`, `currentComputed`, the introspection
functions, and the `watched`/`unwatched` callbacks behave as its
algorithm section describes. The proposal leaves effects to frameworks;
this module adds `Effect`, `batch` and `onCleanup`. It also adds
`Tracker`, a signal with no value, which lets a class keep a reactive
value in an ordinary field.

[tc39]: https://github.com/tc39/proposal-signals

## The API

| Name                                                             | What it is                                                                                                                                                                               |
| ---------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `State<T>`                                                       | A value with `get()` and `set(value)`.                                                                                                                                                   |
| `Computed<T>`                                                    | A cached function of other signals, run when read after a source changed. A subclass may override `compute()` instead of passing a function.                                             |
| `Watcher`                                                        | Told synchronously, inside `set`, when a watched signal might have changed. `watch(signal)`, `watch()` to re-arm, `unwatch(signal)`, `getPending()`. A subclass may override `notify()`. |
| `Effect`                                                         | A function run now and again after any signal it read changes. `effect(fn)` is shorthand for `new Effect(fn)`; `dispose()` stops it. A subclass may override `execute()`.                |
| `signal`                                                         | Field decorator (`@signal var x: T = ...`): stores the value directly on the host instance and lazily allocates a `Tracker` on the first tracked read.                                   |
| `Tracker`                                                        | The dependency-tracking half of a `State`: `reportRead()` and `reportChanged()`, for a value stored elsewhere.                                                                           |
| `batch(fn)`                                                      | Runs `fn`, then the effects its writes caused.                                                                                                                                           |
| `onCleanup(fn)`                                                  | Registers `fn` to run before the current effect's next run, and when it is disposed.                                                                                                     |
| `untrack(fn)`                                                    | Runs `fn` without recording its reads.                                                                                                                                                   |
| `isTracking()`, `currentComputed()`                              | Whether a computed or effect is recording reads, and which.                                                                                                                              |
| `introspectSources`, `introspectSinks`, `hasSources`, `hasSinks` | As in the proposal.                                                                                                                                                                      |
| `SignalOptions<T>`                                               | `{equals?, watched?, unwatched?}`, the second argument of `State` and `Computed`.                                                                                                        |
| `Signal<T>`                                                      | An interface with `get()`, implemented by `State`, `Computed` and `AsyncComputed`.                                                                                                       |
| `AsyncComputed<T>`, `isPending(signal)`                          | A computed whose function is async, and whether a signal depends on one that is running. See [Async computeds](#async-computeds).                                                        |
| `ReactiveNode`                                                   | The base class of all of the above, the type the introspection functions take and return.                                                                                                |

`import * as Signal from 'zena:signals'` gives the proposal's spelling,
`Signal.State` and `Signal.Computed`.

### Differences from the proposal

- **Effects.** The proposal expects effects to be built on a `Watcher`
  and a scheduler. `Effect` is a node of its own: it subscribes to what
  it reads, the way a watched computed does, and runs when the
  outermost write, `batch`, effect run or computed read finishes.
  [Effects](#effects) has the details.
- **Callbacks do not receive the signal as `this`.** The proposal calls
  the computed's function and the watcher's notify callback with the
  signal as `this`, so that one function can serve many signals without
  a closure each. Here the same need is met by subclassing:
  `Computed.compute()`, `Watcher.notify()` and `Effect.execute()` are
  methods a subclass overrides. A `Watcher` callback receives the
  watcher as a parameter, so `new Watcher((w) => …)` can refer to
  itself.
- **Default equality is `==`.** The proposal uses `Object.is`. `==` is
  the same for references without a custom `operator ==`, and differs
  for records and tuples (compared by value), for classes that define
  `operator ==`, and for `NaN`, which is never `==` to itself, so
  setting a `State<f64>` to `NaN` twice notifies twice.
- **`watched` and `unwatched` run when the operation finishes.** The
  proposal calls them in the middle of `watch`, `unwatch` or a
  recomputation, while the graph is being relinked. Here they are queued
  and run, with signals frozen as the proposal requires, once the
  operation that caused them has finished relinking. An error from one
  is thrown from that operation after all queued callbacks ran.
- **Several errors are one `SignalErrors`.** Where the proposal throws
  an `AggregateError` (several notify callbacks failed), this throws a
  `SignalErrors` holding them in order. One error is thrown as itself.
- **`watch` and `unwatch` take one signal per call**, because Zena has
  no rest parameters. `watch()` with no argument re-arms, as in the
  proposal.
- **`getPending()` returns `ReactiveNode`s.** The proposal's caller
  calls `.get()` on each, which needs the value type; in Zena the caller
  tests for the type it watches: `if (n is Computed<void>) n.get()`.
- **An `equals` that throws in `State.set` throws from `set`**, and the
  state keeps its old value. (In `Computed`, as in the proposal, the
  error becomes the computed's value.)

## Graph representation

### Nodes

Every node is one object, except that a `Computed` also has a
one-element array for its value ([Allocation](#allocation) says why).
The graph's bookkeeping is stored in fields
keyed by symbols the module does not export, so user code cannot see or
change it.

| Class                                  | Graph fields                                                                                            |
| -------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| `ReactiveNode` (all nodes)             | `flags: i32`, `version: i64`, `subs` and `subsTail` (the live consumers that read it), `readStamp: i64` |
| `Consumer` (computed, effect, watcher) | adds `deps` and `depsTail` (what it read), `seenEpoch: i64`, `nextQueued`                               |
| `State<T>`                             | adds `value: T`, `options`                                                                              |
| `Computed<T>`                          | adds the function, `options`, the cached value, the cached error                                        |

`flags` holds the node kind and its state: `DIRTY` (a source it read
directly changed), `CHECK` (a source further up changed, so it may be
stale), `COMPUTING`, `QUEUED`, `WATCHING` (a watcher that has not been
notified since it was last armed), `DISPOSED`, `HAS_VALUE`,
`HAS_ERROR`, `HAS_HOOKS`.

`version` increases each time the node's value changes. It is 64 bits
because a consumer compares the version it saw against the current one
for equality. At a million writes a second a 32-bit counter wraps in
about 72 minutes, and a computed that nothing read during exactly that
many writes would then see an equal version and return a stale value.

### Links

A dependency edge is one `Link`:

```
dep, depComputed, sub, version, nextDep, prevSub, nextSub
```

Every link is in its consumer's `deps` list, singly linked, in the
order the consumer first read each source on its last run. A link is
also in its source's `subs` list, doubly linked so it can be removed in
place, but only while the consumer is live.

A consumer is **live** when it is an effect, a watcher, or a computed
that a live consumer reads. Only live consumers are reachable from
their sources. A computed that nothing watches is referenced by nothing
in the graph, so the program can drop it and the garbage collector
takes it, which the proposal's memory-management section asks for.
When a computed gains its first live consumer it adds its own links to
its sources' `subs` lists, and when it loses its last one it removes
them, recursively in both directions.

`depComputed` is `dep` again, typed `Consumer`, when the source is a
computed. Checking a computed's sources has to bring computed sources
up to date, and without this field it would cast each one from
`ReactiveNode` to `Consumer`. On wasmtime a cast whose target is a
superclass of the object's class is a call into the runtime (see
[Measured costs](#measured-costs)).

## Algorithms

### Recording reads

When a computed or effect runs, the global `activeConsumer` points at
it and its `depsTail` starts at null. Each read calls `track`, which
moves `depsTail` along the list left by the previous run:

1. If the source was already read in this run, nothing happens. Each run
   gets a number from a global counter, and a source records the number
   of the run that last read it in `readStamp`, so this test is one
   comparison.
2. If the next link in the old list names the same source, it is reused:
   its version is updated and `depsTail` moves onto it.
3. Otherwise a new link is inserted at `depsTail`.

When the run ends, the links after `depsTail` are the sources the run
did not read again, and they are removed. A computed that reads the
same sources in the same order every run, which is the usual case,
allocates nothing when it runs again.

A source read in a different order on the next run gets a new link and
its old link is removed at the end. That costs an allocation, and
nothing is wrong afterwards.

### Writes: marking

`State.set(value)` compares the value with `equals`. If it is
different, it stores it, increments `version` and the global `epoch`,
and walks `subs`:

- a direct consumer that was clean becomes `DIRTY`, and its own
  consumers are walked with `CHECK`;
- a consumer that was already stale is not walked again; if it was
  `CHECK` and is now a direct consumer it becomes `DIRTY`;
- an effect reached this way is appended to the effect queue;
- a watcher with `WATCHING` set loses it and is appended to the watcher
  queue.

Then each queued watcher's notify callback runs, with reads and writes
forbidden, in the order the walk reached them. Then, if this write is
the outermost operation, the queued effects run.

Both queues are linked through each consumer's `nextQueued` field, so
marking and queueing allocate nothing.

### Reads: bringing a computed up to date

`Computed.get()` calls `refresh` and then records the read:

- `DIRTY`: run the function.
- `CHECK`: walk `deps` in order. For each computed source, `refresh` it
  first. If a source's version differs from the version the link
  recorded, run the function and stop walking: a source after it might
  not be read on the next run, and refreshing it could run code that is
  no longer needed. If no source changed, clear `CHECK` without running.
- Clean and live: nothing to do. A write would have marked it.
- Clean and not live: writes do not reach it, so it compares
  `seenEpoch` with the global `epoch`. If nothing at all was written
  since it was last up to date, nothing to do. Otherwise it walks
  `deps` as for `CHECK`.

Walking sources in the order they were read, and refreshing each
computed source before looking at its version, is the proposal's rule
of recomputing the deepest, left-most dirty computed first. It is what
makes the graph glitch-free: in the example in the overview, `full`
never runs with the new first name and the old last name.

When a computed runs, the new value is compared with the old one using
`equals`. If they are equal the old value is kept and `version` does
not change, so the consumers that are `CHECK` because of this computed
find nothing changed and do not run.

A function that throws stores the error as the computed's value, and
`get` throws it until a source changes.

Reading a computed that is `COMPUTING` throws, because it is a cycle.

### Effects

An effect is a consumer that is always live. Writes mark it the same
way they mark a computed, and add it to the effect queue. The queue is
drained by `settle`, which runs at the end of the outermost operation:
a `set`, a `batch`, an effect run, or a computed's run. A nesting
counter, incremented by each of these, says which one is outermost.

An effect taken off the queue is brought up to date like a computed:
`DIRTY` runs it, `CHECK` checks its sources first. So an effect that
reads a computed whose value did not change does not run.

An effect may write signals. The write queues more effects, and the
same `settle` loop runs them. A write inside a computed's function is
allowed, as in the proposal; the effects it queues run when the
outermost computed read finishes.

An effect created while another effect runs belongs to it: the owner
keeps a list of the effects it created and disposes them before it runs
again and when it is disposed. Without this, an effect that creates an
inner effect would leave one more inner effect subscribed on every run.

If an effect's first run throws, the constructor disposes it and throws.
An error from a later run is thrown from the operation that ran it,
after every queued effect has run.

## Allocation

| Operation                                           | Allocates                                             |
| --------------------------------------------------- | ----------------------------------------------------- |
| `new State(v)`                                      | the `State`                                           |
| `new Computed(fn)`                                  | the `Computed`, and a one-element array for its value |
| `effect(fn)`                                        | the `Effect`                                          |
| first read of a source by a consumer                | one `Link`                                            |
| a run that reads the same sources in the same order | nothing                                               |
| `set`, the marking, the watcher and effect queues   | nothing                                               |
| an untracked read                                   | nothing                                               |
| `Watcher.watch(s)`                                  | one `Link`                                            |
| `getPending()`, the introspection functions         | the returned array                                    |
| `batch(fn)`, `untrack(fn)`                          | the closure the caller wrote                          |
| a `watched`/`unwatched` callback                    | nothing after the first, which creates the queue      |
| a second error from callbacks in one operation      | a list, and the `SignalErrors`                        |

The `SignalOptions` record a caller passes is kept as is; reading
options does not allocate.

The `Computed` value array exists because a field of an arbitrary type
`T` needs a value from the constructor, and a computed has none until
its function first runs. A compiler-supported field that may be unset
until first written, checked by a flag, would remove it. For a `T`
that is a reference type this is a nullable struct field read with
`ref.as_non_null`; for a number it is the zero value.

The benchmark (below) runs its steady-state loops with no garbage
collection at all: in a `perf` profile of 20 million computed reruns,
taken on a module built ahead of time so that compilation is excluded,
no sample falls in the collector.

## Measured costs

`packages/stdlib/benchmarks/signals_bench.zena`, on wasmtime 47 through
`zena run`, an idle machine (load average 0.5):

| Workload                                                               | Per operation          |
| ---------------------------------------------------------------------- | ---------------------- |
| `set`, then `get` at the end of a chain of 100 computeds               | 81 ns per computed run |
| the same chain written as plain objects calling each other, no signals | 2.1 ns per call        |
| one `set` read by 100 effects                                          | 58 ns per effect run   |
| `batch` of 100 `set`s, one effect reading all 100                      | 25 ns per set and read |
| `get` outside any computed                                             | 4.9 ns                 |

Most of the gap between the first two rows is two calls into the
wasmtime runtime that every Zena virtual method call makes. A class's
method table is a struct whose fields are untyped `funcref`s, so a
virtual call loads a `funcref` (`get_interned_func_ref`, a runtime call
on wasmtime, which stores function references in the GC heap as
indices) and casts it to the method's type (`is_subtype`, another
runtime call). An overriding method also casts `this` to its own class,
which is a runtime call when the object's class is a further subclass.
A computed's run makes two virtual calls: `run`, and the function
(`compute`, or the closure call inside it). Before `depComputed` was
added there were four, and the profile showed about half the time in
these runtime calls; with it, about 30%. Typing the method-table fields
with the methods' function types would remove the cast from every
virtual call in Zena.

## Async computeds

### Overview

An `AsyncComputed<T>` is a computed whose function returns a
`Future<T>`. It records every signal the function reads, including reads
made after an `await` and reads made by async functions it calls, and
runs the function again when one of them changes.

```zena
import {State, AsyncComputed, AsyncStatus, effect, isPending} from 'zena:signals';

let userId = new State<i32>(1);
let showPosts = new State<boolean>(false);

let profile = new AsyncComputed<Profile>(async () => {
  let user = await fetchUser(userId.get());
  // Read after an await, and still a dependency.
  if (showPosts.get()) {
    return new Profile(user, await fetchPosts(user));
  }
  return new Profile(user, []);
});

effect(() => {
  if (profile.hasValue) {
    render(profile.get(), isPending(profile));
  }
});
```

Setting `userId` while a fetch is in flight cancels that run and starts
another. Setting `showPosts` after the first `await` has passed does the
same, because the read on the fourth line of the function was recorded.

The shape follows `AsyncComputed` in
[signal-utils](https://github.com/proposal-signals/signal-utils#asynccomputed).
That class records only the reads made before the first `await`, and it
is built from four `State`s, a `Computed` and a `Watcher`. This one is a
single graph node.

### The API

| Name                         | What it is                                                                                                                             |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| `new AsyncComputed<T>(fn)`   | `fn` is `() => Future<T>`. `AsyncComputedOptions<T>` is `{initial?, equals?}`.                                                         |
| `status`                     | `AsyncStatus.Initial` before the first run, `Pending` while a run is in flight, then `Complete` or `Errored`.                          |
| `get()`                      | The value of the last run that completed, also while a newer run is pending. Throws the last run's error, or `NotReady` with no value. |
| `hasValue`, `error`          | Whether `get()` would return, and the error it would throw after a failed run.                                                         |
| `complete`                   | A `Future<T>` for the outcome of the latest run, carried over to the run that supersedes it.                                           |
| `isPending(signal)`          | Whether any `AsyncComputed` that `signal` depends on, directly or through other computeds, is pending.                                 |
| `NotReady`                   | The error `get()` throws before any run has completed and no `initial` was given.                                                      |
| `TaskGroup.observing(reads)` | In `zena:async`: a group whose members report signal reads to `reads`. `AsyncComputed` uses it; see below.                             |

Every member of `AsyncComputed` brings it up to date first, as
`Computed.get()` does: if a source changed, the read cancels the run in
flight and starts another. Nothing runs until something reads.

`status` is not a `TaskState<T>` from `zena:task`
([task.md](task.md)). `TaskState`'s `Pending` carries no value, and a
pending `AsyncComputed` still has the value of its last completed run.

### Reads after an await

A synchronous computed records reads through a global, `activeConsumer`,
which is set while its function runs. An async function returns at its
first `await`, and the rest of it runs later, from the executor, when
`activeConsumer` is null or belongs to something else.

`zena:async` already carries one value across suspensions: the
`CancelScope` ([cancellation.md](cancellation.md)). An async frame stores
the scope that is current when the frame is created, and the frame's
`run()` makes it current again around each step. Async calls start
eagerly, so a callee's frame is created inside its caller's step and
gets the caller's scope.

The scope gains one field, `reads`, of type `ReadObserver | null`.
`ReadObserver` is an abstract class in `zena:async` with no members. A
child scope copies `reads` from its parent, and
`TaskGroup.observing(reads)` creates a group whose scope has the given
value. No frame field is added and the cancellation checkpoint is
unchanged.

Each run of an `AsyncComputed` creates an `AsyncRun`, a `ReadObserver`
that names the computed, and starts the function as the one member of
`TaskGroup.observing(run)`. When a signal is read and `activeConsumer`
is null, `track` reads `currentScope().reads`. If it is an `AsyncRun`
that is still open, the read is recorded against that run's computed.

Three properties follow from rules the scope already has:

- **Callees are tracked.** An async function called from the computed's
  function binds to the same scope, so its reads after its own awaits
  are recorded. So are the members of a `TaskGroup` created inside the
  function, whose scope is a child.
- **Shared work is not tracked.** `TaskGroup.detached()` has no parent
  scope, so a cache fill another caller started records nothing against
  a computed that awaits it. `shielded` installs the root scope, so reads
  in cleanup code are not recorded either.
- **A superseded run records nothing.** Starting a new run cancels the
  old run's group. A cancelled scope raises at the resume checkpoint,
  before the function's code runs again. A run that is inside `shielded`
  at that point keeps running, so the old `AsyncRun` is also marked
  closed, and `track` ignores it.

`untrack(fn)` turns off both kinds of recording while `fn` runs. It
covers the synchronous part of an async function called inside it, and
not the part after that function's first `await`.

#### Cost for programs without an `AsyncComputed`

The check in `track` is a load of a module variable that holds a
function, null until the first `AsyncComputed` is constructed. `track`
does not name `currentScope`, so a program with signals and no
`AsyncComputed` links none of `zena:async`. The benchmark under
[Measured costs](#measured-costs), which has no `AsyncComputed`, is
1,228 bytes larger at `-O2` with these checks (76,869 to 78,097), and
its timings did not change in three interleaved runs of the two builds.

The compiler emits the scope field in async frames only when the program
can cancel something ([cancellation.md](cancellation.md), "The
whole-program gate"). `AsyncComputed` cancels superseded runs, so a
program that uses it has the field, and nothing else about the gate
changes.

#### Links across steps

`track` reuses the links of the previous run in order, with a cursor
(see [Recording reads](#recording-reads)). For an async run the cursor
is kept from one step to the next, and the links past it are removed
when the run settles.

A synchronous run skips a source it has already read by comparing a
number stored on the source with the run's number. An async run has one
number for all its steps. Another consumer's run between two steps can
overwrite the number on a source, and a second read of that source then
adds a second link. Both links are reused in the same positions on the
next run, and a consumer marked twice is marked once, so the only cost
is the extra link.

Members of a group inside the function can read in a different order on
each run. That allocates new links and removes old ones, as it does for
a synchronous computed that reads in a different order.

### Runs

An `AsyncComputed` is a `Consumer`, like `Computed`: writes mark it
`DIRTY` or `CHECK`, it is collected when nothing reads it, and its
consumers link to it the way they link to a computed.

**Starting.** Bringing a stale `AsyncComputed` up to date closes and
cancels the run in flight and starts the function again. The synchronous
part of the function runs inside that read, with `activeConsumer` set,
as a computed's function does. The status becomes `Pending` before the
read returns.

**Settling.** When the function's future completes, the run stores the
value and removes the links it did not reach. If the value is not
`equals` to the previous one, the node's version increases and its
consumers are marked, as for `State.set`. A failed run stores the error
and drops the value. A cancelled run changes nothing. Settling happens
in the executor, outside any other consumer's run, so effects run before
it returns.

**A source that changes during a run.** The node is marked `DIRTY` and
its live consumers are marked `CHECK`. The next read of any member
starts a new run. If the old run settles before anything reads, its
value is stored, and the node is still `DIRTY`, so the next read
restarts it. A reader therefore never sees `Complete` for a value
computed from a source that has since changed.

**Before the first value.** `get()` throws `NotReady` unless the
constructor was given `initial`. A `Computed` that calls `get()` stores
the thrown error as its value and rethrows it to its own readers
([Reads](#reads-bringing-a-computed-up-to-date)), so "not ready" reaches
everything downstream with no new mechanism, and each of them runs again
when the value arrives. Code that wants to show something meanwhile
tests `hasValue` or `status`.

### Pending

A signal is _pending_ when an `AsyncComputed` it depends on is running,
so its value may be about to change. A derived signal is pending for as
long as that run takes, also when the run ends with the value it already
had: the status goes from `Complete` to `Pending` and back while the
value stays the same, and a consumer that shows a spinner needs both
changes.

Consumers that read only the value should not run for those changes. So
the status is a separate source:

- An `AsyncComputed` has a `Tracker` for its status, created on the
  first tracked read of `status`. Reading `status` records a read of the
  node and of the tracker. A status change with an equal value changes
  only the tracker, so only consumers that read the status run.
- `isPending(signal)` brings `signal` up to date and walks its sources.
  For each `AsyncComputed` it reaches, it reads `status`. The caller is
  then a direct consumer of those statuses. The computeds between the
  caller and the `AsyncComputed` store nothing and do not run when the
  status changes.

A graph with no caller of `isPending` or `status` creates no trackers
and does no walk. A caller pays one walk of its sources each time it
runs. Wrapping the call in a `Computed<boolean>` stops consumers further
down from running when the answer is unchanged.

**Becoming pending needs no notification of its own.** A run starts
because a source of the `AsyncComputed` changed, and that write already
marked the node's consumers, the status readers among them. When one of
them checks its sources, it brings the `AsyncComputed` up to date, which
starts the run and increases the tracker's version, and then finds the
tracker changed. The tracker's consumers are marked only when a run
settles.

**A changed set of sources.** Suppose `c` is
`if (useCache.get()) cached.get() else profile.get()`, and an effect
shows a spinner from `isPending(c)`. `useCache` becomes false while
`profile` is pending and happens to hold the value `cached` had. `c`
runs, now reads `profile`, and returns an equal value, so its version
does not change and the effect is not told to walk again. To close this,
the walk sets a flag on each computed it passes through, and a flagged
computed whose run added or removed a link increases its version even
when its value is equal. That costs the computed's other consumers one
extra run, only for computeds something asked about, and only when their
sources change.

**Diamonds.** The walk visits a computed once per path to it. A graph in
which many paths lead to the same computed makes the walk slow, and a
visited mark would fix that at the cost of a field or a second pass to
clear it. This is left until a graph shows the problem.

### Limits

- An async function started inside a synchronous `Computed`'s function
  binds to whatever scope is current. Its reads after an `await` go to
  the enclosing `AsyncComputed`'s run if there is one, and are otherwise
  not recorded. A computed's function should not start async work; the
  purity inference ([pure-functions.md](pure-functions.md)) can report
  it.
- Two reads of a source in different steps can see different values only
  if the source changed in between, and that change supersedes the run.
  A completed run therefore read each source at a value it still had
  when the run completed, unless the node was not live, in which case
  the next read restarts it.
- Effects cannot be async. The same `ReadObserver` would serve an effect
  whose function awaits.

### Alternatives considered

**A context record beside the scope.** `{scope, reads}`, immutable, with
frames storing the record. Recording and cancellation could then nest
independently: `untrack` could cover a whole async call without a new
scope. It costs an allocation for each `TaskGroup` and a second load at
each checkpoint. The scope's rules for `detached` and `shielded` are the
ones recording wants, so the field is on the scope.

**A pending flag stored on every node.** Each computed would keep a bit,
set when it reads a pending source. The bit changes without the value
changing, so either every consumer downstream runs at the start and the
end of each fetch, or each node needs a second version for the bit.
Reading the statuses directly gives the same answer and costs only the
consumers that ask.

**Throwing `NotReady` for a pending value, as Solid 2.0 does.** There a
read of a pending value throws also when an older value exists, and
writes whose consequences are loading are held back until they resolve.
Holding writes gives one consistent screen across several async sources.
It needs a second value for each written signal and a record of which
pending change owns it, in every graph. Here a read of a pending
`AsyncComputed` returns the older value, and `set` stays synchronous.

**Building on `Task`.** [task.md](task.md) expects an async computed to
own a `Task`. `Task` reports changes through a microtask, restores the
previous state when cancelled, and creates its own group. `AsyncComputed`
needs the status to be `Pending` before the read that started the run
returns, and needs to create the group itself to set `reads`. It uses
`TaskGroup` directly, which is what `Task` is built from.

## Signals as class fields

### What a field decorator would generate

A class with reactive fields written the obvious way holds a `State`
per field:

```zena
class Todo {
  title = new State<String>('');
  done = new State<boolean>(false);
}
```

Each `Todo` is then three objects, and every read of `done` loads the
`State` before loading the value. A field decorator could instead keep
the value in the class and a `Tracker` beside it, created only when
something reactive reads the field:

```zena
class Todo {
  @signal var done = false;
}
```

would become

```zena
class Todo {
  var #done = false;
  var #doneTracker: Tracker | null = null;

  done: boolean {
    get {
      if (isTracking()) {
        this.#doneTracker ??= new Tracker();
        (this.#doneTracker as Tracker).reportRead();
      }
      return this.#done;
    }
    set(value) {
      if (value != this.#done) {
        this.#done = value;
        let tracker = this.#doneTracker;
        if (tracker != null) {
          tracker.reportChanged();
        }
      }
    }
  }
}
```

`packages/stdlib/zena/signals.zena` exports `decorator signal<T>(var value: T)`
implementing this lowering, tested in
`packages/stdlib/tests/signals/decorator_test.zena` (and the hand-written
equivalent in `packages/stdlib/tests/signals/tracker_test.zena`).

Compared with a `State` field:

- A `Todo` that no computed or effect ever reads is one object. Its
  fields cost one value and one null reference each, and reads and
  writes touch only the `Todo`.
- Every read loads the value from the `Todo` directly. Outside a
  computed it also reads one global, to find that nothing is tracking.
- A write with no tracker yet does nothing beyond storing the value:
  if no tracker exists, no consumer has ever read this field, so there
  is nothing to mark. This is also why the tracker can be created late.
- Once a computed reads the field, the `Tracker` exists and costs the
  same as a `State` without its value field.

The `Tracker` is created on the first read inside a computed, not on
the first read anywhere, so a class used outside reactive code never
creates one.

### Full explosion

The lowering above keeps one heap object per observed field. Removing
that too means a link's source can no longer be an object of its own: a
consumer that read `todo.done` has to name the pair (the `Todo`, the
`done` field). One representation:

- the class gains one subscriber list for all its reactive fields, and
  a version per field, stored inline;
- a `Link` gains a field index;
- writing field _i_ walks the class's subscriber list and marks only
  the links whose index is _i_;
- checking whether a source changed reads the version of field _i_
  from the class, which is a virtual call through an interface the
  class implements, since the graph code does not know the class.

This costs every consumer a virtual call per source check, and a write
walks every subscriber of every field of the object. It also has to
survive the class already extending something else, so the subscriber
list cannot come from a base class. The lazy tracker gets most of the saving (nothing allocated
for objects nobody observes, no indirection on reads) without these
costs, so it is the proposed lowering.

### Computed getters

A getter could be lowered the same way, to a field holding a lazily
created `Computed` subclass whose `compute()` calls the getter's body
on the owning object. That needs no closure per instance, only the
`Computed`, and only for objects whose getter is read in a reactive
context. The subclass is generated once per class.

## Compiler work this points at

- **Field decorators** that can generate private fields and accessors,
  for `@signal` and a computed getter. Zena's decorators today are
  built into the compiler ([decorators.md](decorators.md)).
- **Fields that may be unset until first written**, to drop the
  `Computed` value array.
- **Initializers on symbol-keyed fields.** `var [flags]: i32 = 0` fails
  in the code generator ("field name shape",
  [#717](https://code.rictic.com/justin/zena/issues/717)); the library
  sets these fields in constructors instead.
- **Typed method-table slots**, to take the `funcref` cast off every
  virtual call ([#718](https://code.rictic.com/justin/zena/issues/718)).
  This is the largest single cost in the measurements above, and it
  applies to all Zena code on wasmtime.

## Alternatives considered

**Arrays of sources per consumer.** The proposal's polyfill, from
Angular, stores a consumer's sources and the versions it saw in
parallel arrays, and a source's live consumers in another array with
each consumer's index in it. A run that reads the same sources writes
the same slots, so it allocates nothing either. In Zena each growable
array is two objects (the array and its storage), so a consumer with
one source costs four objects and its storage grows by copying. One
`Link` per edge, reused in order, is one object per edge with no
copying. [alien-signals][alien] uses the same linked-list layout in
JavaScript.

**Subscribing every computed to its sources.** Linking every consumer
into its sources' lists, whether live or not, makes writes reach every
computed and removes the epoch check. It also makes every computed
reachable from its sources for as long as they live, so an unwatched
computed is never collected, which the proposal asks implementations to
avoid.

**Effects on top of `Watcher`.** The proposal's sample effect is a
`Computed` watched by a shared `Watcher`, with a microtask to run
pending computeds. Each effect is then a `Computed` and a link from the
watcher, and every write runs the notify callback to schedule work.
Making the effect a consumer itself is one object, and its queueing is
part of the marking walk. `Watcher` remains for frameworks that need
their own scheduling, such as running effects once per frame.

[alien]: https://github.com/stackblitz/alien-signals

## Open questions

- **Scheduling effects later.** Effects run synchronously at the end of
  the outermost operation. A UI that wants them once per frame can use
  a `Watcher` today; a scheduler hook on `Effect` would let effects use
  the same queue.
- **Renaming `CancelScope`.** With `reads` it carries more than
  cancellation. The compiler finds `currentScope` and the scope's
  methods by name, and the bootstrap compiles `zena:async`, so a rename
  takes a reseed.
- **A loading boundary in ZenaFX.** A hole that reads a computed whose
  value is `NotReady` could show a fallback. That belongs to the widget
  design ([zenafx-widget-authoring.md](zenafx-widget-authoring.md)).
