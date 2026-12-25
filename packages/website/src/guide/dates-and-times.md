---
title: 'Dates and Times'
description: 'Working with civil dates and times, exact instants, durations, time zones, calendars, and monotonic clocks in Zena.'
---

Zena's `zena:time` standard library provides civil dates and times, exact
Unix-epoch instants, calendar durations, time zones, opt-in non-ISO calendars,
and monotonic clocks. Its data model follows
[JavaScript's Temporal API](https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/Temporal),
adapted to keep WebAssembly binaries small: ISO 8601 math is built in, while
IANA time zone tables and non-ISO calendars are either delegated to the host or
imported selectively from opt-in packages (`zena-lang:tzdata` and
`zena-lang:calendars`).

See the [`zena:time` API reference](/api/time/) for full signatures.

## Concepts

Dates and times are easy to get wrong when one type tries to represent every
kind of temporal value. A timestamp in a log file marks a single global point in
time that has to be converted into a time zone before displaying a local clock
reading. A birthday or a recurring 9:00 AM standup represents the same wall-clock
date or time regardless of time zone. Scheduling a meeting "one day from now" in
a local time zone has to account for daylight saving time transitions, where a
day can be 23 or 25 hours long.

`zena:time` separates these into distinct types:

- **Civil dates and times** (`Date`, `Time`, `DateTime`, `YearMonth`,
  `MonthDay`): wall-clock calendar and time values with no time zone attached,
  at the precision you need.
- **Exact instants** (`Instant`): a single point on the global UTC timeline with
  nanosecond precision.
- **Zoned date-times** (`ZonedDateTime`): an exact `Instant` paired with a
  `TimeZone`, combining exact-time identity with DST-aware calendar arithmetic.
- **Durations and spans** (`Duration`, `TimeSpan`): calendar and wall-clock
  durations versus exact nanosecond intervals.
- **Monotonic clocks** (`Mark`, `monotonic()`, `sleep()`): steady elapsed timing
  that never jumps backward when the system wall clock adjusts.
- **Time zones and calendars** (`TimeZone`, `Calendar`, `CalendarDate`):
  pluggable interfaces that keep heavy IANA zone tables and non-ISO calendar
  rules out of binaries that do not need them.

All date, time, duration, and zoned classes are immutable, overload arithmetic
and comparison operators (`+`, `-`, `==`, `<`), and support
[builder syntax](/guide/builder-syntax/) for multi-field construction.

## Choosing the right type

| Type            | What it represents                                       | Example                                       |
| --------------- | -------------------------------------------------------- | --------------------------------------------- |
| `Date`          | Calendar date without a time or time zone                | `2026-12-24`                                  |
| `Time`          | Wall-clock time of day without a date or time zone       | `14:30:00`                                    |
| `DateTime`      | Combined civil date and time without a time zone         | `2026-12-24T14:30:00`                         |
| `YearMonth`     | Calendar year and month                                  | `2026-12`                                     |
| `MonthDay`      | Recurring calendar month and day                         | `12-24`                                       |
| `Instant`       | Exact point on the UTC timeline (nanosecond precision)   | `2026-12-24T19:30:00Z`                        |
| `ZonedDateTime` | Exact `Instant` paired with a `TimeZone`                 | `2026-12-24T14:30:00-05:00[America/New_York]` |
| `UtcOffset`     | Fixed signed offset from UTC (`±HH:MM[:SS]`)             | `-05:00`                                      |
| `Duration`      | Calendar and wall-clock span (years through nanoseconds) | `P1Y2M3DT4H`                                  |
| `Mark`          | Monotonic clock reading (unboxed `i64` nanoseconds)      | `monotonic()`                                 |
| `TimeSpan`      | Exact signed nanosecond span (unboxed `i64`)             | `milliseconds(50)`                            |

## Value semantics

All civil, exact, zoned, and duration classes are strictly immutable — methods
like `with()`, `add()`, `subtract()`, and `round()` return new values.

- **Equality (`==`, `!=`, `equals`)**: Every type compares by value.
  `ZonedDateTime` equality checks both the exact instant and the time zone ID
  (two zoned values representing the same instant in different time zones are
  not `==`). `Duration` compares its individual fields without balancing.
- **Ordering (`<`, `<=`, `>`, `>=`, `compareTo`)**: `Date`, `Time`, `YearMonth`,
  `DateTime`, `Instant`, `ZonedDateTime` (ordered by exact instant),
  `UtcOffset`, `CalendarDate`, `Mark`, and `TimeSpan` define chronological
  ordering. `MonthDay` and `Duration` are not directly ordered because
  `MonthDay` has no year and calendar durations depend on a reference date.
- **Hashing (`Hashable`)**: All class types implement `Hashable` consistently
  with `==`, so they work directly as `HashMap` keys and `HashSet` elements.
- **Formatting (`Stringable`)**: All class types implement `Stringable`,
  formatting to ISO 8601 / RFC 9557 strings.

## Civil dates and times

Civil types represent calendar and wall-clock values with no time zone attached.
Construct them with [builder syntax](/guide/builder-syntax/), positional
constructors, or string parsing:

```zena
import { Date, DateTime, Duration, Overflow, Time } from 'zena:time';

let d = Date { year: 2026, month: 12, day: 24 };
let t = Time { hour: 14, minute: 30 };
let dt = DateTime { year: 2026, month: 12, day: 24, hour: 14, minute: 30 };

// Copy with updated fields
let nextMonth = d.with({ month: 1, year: 2027 });

// Arithmetic with operators or explicit options
let jan31 = new Date(2026, 1, 31);
let feb28 = jan31 + Duration { months: 1 }; // constrains to 2026-02-28
let strict = jan31.add(Duration { months: 1 }, { overflow: Overflow.Reject }); // throws TimeError
```

All ordered types (`Date`, `Time`, `YearMonth`, `DateTime`, `Instant`,
`ZonedDateTime`, `UtcOffset`) overload `==`, `!=`, `<`, `<=`, `>`, and `>=`:

```zena
let a = Date { year: 2026, month: 3, day: 1 };
let b = Date { year: 2026, month: 3, day: 15 };
let diff = a.until(b); // Duration { days: 14 }
```

## Exact instants, durations, and monotonic clocks

Use `Instant` for timestamps and wall-clock measurements, and `Mark` /
`TimeSpan` for elapsed timing and timers. Keeping them distinct prevents
accidentally mixing wall-clock jumps with monotonic intervals.

```zena
import {
  Duration, Instant, milliseconds, monotonic, now, sleep,
} from 'zena:time';

// Wall-clock instant
let ts = now();
let fromMs = Instant.fromEpochMilliseconds(1700000000000 as i64);
let fromUs = Instant.fromEpochMicroseconds(1700000000000000 as i64);
let later = ts + Duration { minutes: 5 };

// Monotonic timing and async sleep
let start = monotonic();
await sleep(milliseconds(50));
await sleep(Duration { seconds: 1 });
let elapsed = monotonic() - start; // TimeSpan (unboxed i64 nanoseconds)
```

`Duration` stores 10 signed fields (`years` through `nanoseconds`) and supports
balancing and rounding via `round()` and `total()`:

```zena
import { Duration, RoundingMode, TimeUnit } from 'zena:time';

let d = Duration { minutes: 90, seconds: 45 };
let rounded = d.round({
  largestUnit: TimeUnit.Hour,
  smallestUnit: TimeUnit.Minute,
  roundingMode: RoundingMode.HalfExpand,
}); // PT1H31M
```

## Parsing and formatting

Every civil, exact, zoned, and duration type follows Zena's standard parsing
convention:

- **`T.parse(text): T | null`** returns `null` when `text` is invalid.
- **`T.from(text): T`** throws `TimeError` with a diagnostic message when
  `text` is invalid.

```zena
import { Date, Instant, RoundingMode, TimeUnit } from 'zena:time';

let maybe = Date.parse('not-a-date'); // null
let ok = Date.from('2026-12-24');     // Date

let inst = Instant.from('2026-12-24T19:30:00.123456789Z');
inst.toString(); // '2026-12-24T19:30:00.123456789Z'
inst.toString({ fractionalSecondDigits: 3 }); // '2026-12-24T19:30:00.123Z'
inst.toString({
  smallestUnit: TimeUnit.Second,
  roundingMode: RoundingMode.HalfExpand,
}); // '2026-12-24T19:30:00Z'
```

## Time zones and `ZonedDateTime`

`ZonedDateTime` pairs an exact `Instant` with a `TimeZone` and performs
DST-aware calendar arithmetic.

`zena:time` itself bundles zero IANA time zone data. `FixedTimeZone.UTC`,
`FixedTimeZone.fromOffset(offset)`, and the RFC 8536 TZif binary parser
(`TzifTimeZone`) are always available on every target:

```zena
import {
  DateTime, FixedTimeZone, Instant, UtcOffset, ZonedDateTime,
} from 'zena:time';

let utc = ZonedDateTime.fromInstant(Instant.from('2026-12-24T19:30:00Z'), FixedTimeZone.UTC);
let ist = FixedTimeZone.fromOffset(UtcOffset.from('+05:30'));
let inIndia = utc.withTimeZone(ist);
```

Where IANA time zones (like `'America/New_York'` or `'Asia/Tokyo'`) come from
depends on your compilation target:

### On `component` and `zena-component` (WASI)

Call `loadTimeZone(id)` to load compiled TZif files on demand from `$TZDIR`,
`/usr/share/zoneinfo`, or `/etc/zoneinfo` when the host grants filesystem
access:

```zena
import { Duration, Instant, ZonedDateTime, loadTimeZone } from 'zena:time';

let ny = await loadTimeZone('America/New_York');
if (ny != null) {
  let zdt = ZonedDateTime.fromInstant(Instant.from('2026-03-08T06:30:00Z'), ny);
  // Spring-forward: 01:30 EST + 1 hour -> 03:30 EDT
  let after = zdt + Duration { hours: 1 };
}
```

### On `zena-js` (JavaScript hosts)

Call `timeZone(id)` to delegate IANA time zone resolution directly to the host's
JavaScript `Temporal` (or `Intl.DateTimeFormat`) implementation with zero
bundled zone data:

```zena
import { nowZonedDateTime, timeZone } from 'zena:time';

let tz = timeZone('America/New_York');
let localNow = nowZonedDateTime();
```

### Standalone Wasm without host zoneinfo (`zena-lang:tzdata`)

When targeting `core`, `js`, or a WASI sandbox without filesystem access to
`/usr/share/zoneinfo`, add the opt-in `zena-lang:tzdata` package.

Import individual zone functions from region subpaths so the compiler
tree-shakes out every zone your program does not call:

```zena
import { Instant, ZonedDateTime } from 'zena:time';
import { newYork } from 'zena-lang:tzdata/america';
import { tokyo } from 'zena-lang:tzdata/asia';

let instant = Instant.from('2026-07-04T16:00:00Z');
let nyc = ZonedDateTime.fromInstant(instant, newYork());
let jst = ZonedDateTime.fromInstant(instant, tokyo());
```

Region subpaths are `africa`, `america`, `antarctica`, `asia`, `atlantic`,
`australia`, `etc`, `europe`, `indian`, and `pacific`.

If zone identifiers come from runtime input (such as parsing RFC 9557 strings),
import `timeZone` from the package root instead. It resolves all bundled
canonical zones and IANA link aliases (such as `US/Eastern`, `Asia/Calcutta`,
`Europe/Kiev`, and `UTC`):

```zena
import { ZonedDateTime } from 'zena:time';
import { timeZone } from 'zena-lang:tzdata';

let zdt = ZonedDateTime.from('2026-07-04T12:00:00-04:00[America/New_York]', timeZone);
```

::: note Binary size trade-off
Calling `timeZone(id)` from `zena-lang:tzdata` retains the full bundled zone
table in the compiled Wasm binary. When your program only needs a fixed set of
zones, import them from the region subpaths so only those zones are included.
:::

## Non-ISO calendars

Core `Date`, `DateTime`, and `ZonedDateTime` values always use the ISO 8601
Gregorian calendar, keeping their layout compact and free of calendar dispatch
overhead.

To project dates into another calendar system, wrap an ISO `Date` in
`CalendarDate`:

```zena
import { CalendarDate, Date, JapaneseCalendar } from 'zena:time';

let reiwa = CalendarDate.fromIso(new Date(2026, 12, 24), JapaneseCalendar.INSTANCE);
// reiwa.era == 'reiwa', reiwa.eraYear == 8, reiwa.month == 12, reiwa.day == 24
```

`zena:time` includes four built-in calendars: `IsoCalendar`, `GregorianCalendar`,
`BuddhistCalendar`, and `JapaneseCalendar`.

- **On `zena-js`**: `calendar(id)` from `zena:time` delegates any CLDR/Temporal
  calendar identifier (`'hebrew'`, `'persian'`, `'chinese'`, `'islamic-civil'`,
  etc.) to the JS host's `Temporal` implementation.
- **On WASI and core targets**: Add the opt-in `zena-lang:calendars` package,
  which provides pure-Zena implementations for `roc`, `hebrew`, `islamic-civil`,
  `islamic-tbla`, `persian`, `coptic`, `ethiopic`, `ethioaa`, and `indian`.

Import a single calendar from its subpath so unused calendars are tree-shaken:

```zena
import { CalendarDate, Date } from 'zena:time';
import { HebrewCalendar } from 'zena-lang:calendars/hebrew';
import { PersianCalendar } from 'zena-lang:calendars/persian';

let h = CalendarDate.fromIso(new Date(2026, 9, 12), HebrewCalendar.INSTANCE);
// h.year == 5787, h.monthCode == 'M01', h.day == 1

let p = CalendarDate.fromIso(new Date(2024, 3, 21), PersianCalendar.INSTANCE);
// p.year == 1403, p.month == 1, p.day == 2
```

For runtime calendar lookup across all bundled and built-in calendars, use
`calendar(id)` from `zena-lang:calendars`.

## JavaScript `Temporal` interop (`zena-js`)

On `--target zena-js`, `zena:time` exposes locale formatting via host
`Intl.DateTimeFormat` and explicit conversions to and from JS `Temporal.*`
objects:

```zena
import {
  Date, Instant, formatLocale, fromJsDate, timeZone, toJsDate,
} from 'zena:time';

let d = Date { year: 2026, month: 12, day: 24 };
let jsDate = toJsDate(d);       // JS Temporal.PlainDate
let roundTrip = fromJsDate(jsDate);

let tz = timeZone('America/New_York');
if (tz != null) {
  let formatted = formatLocale(Instant.from('2026-12-24T19:30:00Z'), tz, 'en-US');
}
```

Matching helpers exist for `Instant` (`toJsInstant`/`fromJsInstant`),
`Duration` (`toJsDuration`/`fromJsDuration`), and `ZonedDateTime`
(`toJsZonedDateTime`/`fromJsZonedDateTime`).
