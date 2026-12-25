---
title: 'Dates and Times in Zena: Temporal Ideas, Wasm-Sized Binaries'
description: 'Introducing zena:time, zena-lang:tzdata, and zena-lang:calendars — a Temporal-inspired date and time library built for WebAssembly.'
date: 2026-12-24T21:30:00Z
author: justinfagnani
tags:
  - announcements
---

`zena:time` now has a full date and time library, along with two companion
packages: `zena-lang:tzdata` for embedded IANA time zones and
`zena-lang:calendars` for non-ISO calendars.

Until recently, `zena:time` was just a small home for `monotonic()`, `sleep()`,
and a `formatTimestamp()` helper. Now it covers civil dates and times, exact
instants, calendar durations, RFC 9557 parsing and formatting, DST-aware time
zones, and pluggable calendars — while still keeping Wasm binaries small.

## Standing on Temporal's shoulders

JavaScript's [Temporal](https://tc39.es/proposal-temporal/docs/) proposal did
years of hard design work on date and time APIs, and the reception has been
good enough that libraries in other languages (like Rust's `jiff`) have adopted
its core model. We did the same.

The central idea is separating concepts that older date libraries mashed into
one mutable class:

- **Civil types** (`Date`, `Time`, `DateTime`, `YearMonth`, `MonthDay`) have no
  time zone. A birthday or a recurring 9:00 AM standup is a civil value.
- **Exact time** (`Instant`) is a point on the UTC timeline with nanosecond
  precision.
- **Zoned time** (`ZonedDateTime`) pairs an `Instant` with a `TimeZone` so
  arithmetic respects DST transitions.
- **Spans** (`Duration`) keep calendar units (`years`, `months`, `days`) and
  time units (`hours` through `nanoseconds`) distinct until you choose a
  reference date or rounding unit.

## Where Zena does things differently

Copying Temporal verbatim into a WebAssembly language would leave a few things
on the table — and introduce a binary-size problem. Here is where `zena:time`
adapts the model to Zena:

- **No `Plain` prefix**: JavaScript needed `PlainDate` and `PlainTime` to avoid
  colliding with `Date`. Zena has no legacy `Date` class, so civil types are
  just `Date`, `Time`, `DateTime`, `YearMonth`, and `MonthDay`.
- **Builder syntax and operators**: Multi-field types use Zena's builder syntax
  and operator overloading, so you write `Date { year: 2026, month: 12, day: 24 } + Duration { days: 7 }`
  instead of chained `.from({...}).add({...})` calls.
- **Monotonic clocks stay separate**: `monotonic()` returns a `Mark` and
  subtracting two marks gives a `TimeSpan` — both erased `extension class`es on
  `i64` with zero heap allocation in tight timing loops. `sleep()` accepts
  either a `TimeSpan` (`milliseconds(50)`) or a `Duration` (`Duration { seconds: 1 }`).
- **ISO 8601 by default, opt-in calendars**: Core `Date` and `DateTime` do not
  carry a calendar field. When you need Gregorian eras, Japanese eras, Hebrew
  leap months, or the Persian calendar, you project an ISO `Date` through
  `CalendarDate`.
- **Zero bundled TZDB bloat**: `zena:time` includes a pure-Zena RFC 8536 TZif
  parser (`TzifTimeZone`), but ships zero IANA time zone tables inside the
  standard library.

## A quick tour

### Civil dates, times, and durations

```zena
import { Date, DateTime, Duration, Time } from 'zena:time';

let launch = Date { year: 2026, month: 12, day: 24 };
let nextWeek = launch + Duration { days: 7 }; // 2026-12-31

let standup = Time { hour: 9, minute: 30 };
let meeting = DateTime.from('2026-12-24T09:30:00');
let diff = launch.until(nextWeek); // P7D
```

Every type is immutable and exposes `T.parse(text): T | null` alongside a
throwing `T.from(text): T`, matching `BigInt`, `Decimal`, and `URL` in the rest
of the standard library.

### Instants and monotonic timing

```zena
import { Duration, Instant, milliseconds, monotonic, now, sleep } from 'zena:time';

let timestamp = now().toString({ fractionalSecondDigits: 3 });

let start = monotonic();
await sleep(milliseconds(50));
let elapsed = monotonic() - start;
```

### Time zones without shipping a 400 KB table

How you load IANA time zones depends on where your Wasm module runs:

- **On `zena-js`** (browsers, Node, Deno, Cloudflare Workers): `timeZone('America/New_York')`
  and `calendar('hebrew')` delegate directly to the host's JavaScript `Temporal`
  and `Intl` APIs, adding zero zone or calendar data to your Wasm binary.
- **On WASI (`component` / `zena-component`)**: `await loadTimeZone('America/New_York')`
  reads compiled TZif files on demand from `$TZDIR` or `/usr/share/zoneinfo`.
- **On standalone Wasm without a filesystem**: Add `zena-lang:tzdata` and
  import only the zones you need from region subpaths so the compiler
  tree-shakes out the rest:

```zena
import { Instant, ZonedDateTime } from 'zena:time';
import { newYork } from 'zena-lang:tzdata/america';

let instant = Instant.from('2026-07-04T16:00:00Z');
let nyc = ZonedDateTime.fromInstant(instant, newYork());
// 2026-07-04T12:00:00-04:00[America/New_York]
```

And if you need non-ISO calendars outside JS hosts, `zena-lang:calendars`
provides pure-Zena implementations (`hebrew`, `persian`, `islamic-civil`,
`islamic-tbla`, `coptic`, `ethiopic`, `ethioaa`, `indian`, and `roc`) with the
same per-calendar subpath tree-shaking:

```zena
import { CalendarDate, Date } from 'zena:time';
import { HebrewCalendar } from 'zena-lang:calendars/hebrew';

let roshHashanah = CalendarDate.fromIso(new Date(2026, 9, 12), HebrewCalendar.INSTANCE);
// 5787-M01-01
```

## Where to go next

- Read the [Dates and Times guide](/guide/dates-and-times/) for a full
  walkthrough of civil types, rounding, DST disambiguation, target differences,
  `zena-lang:tzdata`, `zena-lang:calendars`, and JS `Temporal` interop.
- Browse the [`zena:time` API reference](/api/time/) for every type, method,
  and option.
