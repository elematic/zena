# Date and Time Library (`zena:time`)

## Overview

`zena:time` is Zena's standard library for civil dates and times, exact epoch instants, calendar durations, time zones, monotonic clocks, and timers. Its data model follows TC39 Temporal—separating wall-clock dates and times from exact Unix-epoch instants and calendar-aware durations—adapted to Zena's compilation targets and type system:

- **Pay-for-what-you-use binary size**: ISO 8601 date and time math stays small (~2–12 KB after reachability pruning). IANA time zone data, non-ISO calendars, and locale formatting are excluded unless imported or delegated to the host.
- **Host delegation on `zena-js`**: Time zone resolution, non-ISO calendars, system clock and timezone queries, and locale formatting delegate to the JavaScript host's `Temporal` and `Intl` APIs, avoiding bundled tables in JS-targeted Wasm modules.
- **Low-allocation data layout**: Single-word civil types pack all fields into one `i32` or `i64` inside immutable `final class`es ready for migration to Zena's planned `value class`es. Tight-loop monotonic timing types (`Mark`, `TimeSpan`) remain erased `extension class`es on `i64`.
- **Idiomatic Zena surface**: Uses optional-field records, operator overloading, builder syntax for multi-field types, and getter refinement types, while omitting features whose trade-offs do not pay off.

---

## Module Structure and Monotonic Unification

### One Unified `zena:time` Module

All date, time, clock, and timer APIs live in `zena:time`. Unifying the existing timer-only `zena:time` with the calendar and wall-clock API resolves two name collisions:

- **Wall-clock `Instant` and monotonic `Mark`**: `Instant` is the Unix-epoch wall-clock point in time (matching Temporal and `wasi:clocks/system-clock`). The monotonic clock reading returned by `monotonic()` is `Mark` (matching `wasi:clocks/monotonic-clock@0.3.0`'s `type mark = u64`), keeping monotonic and wall clocks statically distinct.
- **Calendar `Duration` and exact `TimeSpan`**: `Duration` is the 10-field calendar and wall-clock duration (matching Temporal). The unboxed `i64` nanosecond span returned by `monotonic() - start` and helpers like `milliseconds(50)` is `TimeSpan` (`extension class on i64`). `sleep()` and `Instant` operators overload on both `TimeSpan` (zero-allocation fast path) and `Duration`, so `await sleep(milliseconds(50))`, `await sleep(Duration { seconds: 5 })`, and `now + milliseconds(500)` all work.
- **`formatTimestamp()`**: Replaced by `Instant.fromEpochNanoseconds(...).toString()` / `Instant.fromEpochMilliseconds(...).toString()`.

### Type Naming

Civil types drop Temporal's `Plain` prefix, matching Rust's `jiff::civil` (`Date`, `Time`, `DateTime`) and avoiding `Local*`'s ambiguity with the machine's local time zone:

- Civil (no time zone): `Date`, `Time`, `DateTime`, `YearMonth`, `MonthDay`
- Exact and zoned: `Instant`, `ZonedDateTime`, `UtcOffset`, `TimeZone`
- Spans: `Duration` (10-field calendar/wall-clock), `TimeSpan` (unboxed `i64` nanoseconds)
- Monotonic clock: `Mark` (unboxed `i64` nanoseconds from an unspecified origin)

### Target Availability and Binary Size Isolation

`zena:time` is importable on all five compilation targets (`core`, `js`, `zena-js`, `component`, `zena-component`):

- Pure value types (`Date`, `Time`, `DateTime`, `YearMonth`, `MonthDay`, `Instant`, `Duration`, `TimeSpan`, `UtcOffset`, `TimeZone`, `ZonedDateTime`) require no host imports and run on every target.
- Host-dependent functions (`monotonic()`, `sleep()`, `now()`, `nowZonedDateTime()`, `nowDateTime()`, `nowDate()`, `nowTime()`, `systemTimeZoneId()`, `loadTimeZone()`, `timeZone()`, `calendar()`, `formatLocale()`, and JS interop helpers) live in target entry points (`core.zena`, `component.zena`, `host.zena`) backed by `core-time.zena`. Zena's reachability analysis (RTA) prunes unreferenced functions, so a `core` or `js` program using date and time types links zero clock code, and a program calling only `sleep()` and `monotonic()` links zero calendar or parsing code.

### Package and Submodule Layout

```text
packages/stdlib/zena/time/
  core-time.zena       # Shared pure-Zena exports re-exported by every target
  core.zena            # Virtual entry (core, js): hostless pure-Zena implementation
  component.zena       # Virtual entry (component, zena-component): WASI clocks + loadTimeZone()
  host.zena            # Virtual entry (zena-js): @zena-lang/runtime host delegation
  monotonic.zena       # Mark and TimeSpan (extension classes on i64), milliseconds(), nanoseconds()
  iso.zena             # Proleptic Gregorian / Hinnant civil-date & time integer kernels
  rounding.zena        # Exact 128-bit integer rounding across all 9 RoundingMode variants
  civil.zena           # Date, Time, YearMonth, MonthDay, DateTime
  instant.zena         # Instant (seconds: i64, nanoseconds: i32)
  duration.zena        # Duration (10-field signed duration)
  offset.zena          # UtcOffset (packed i32 seconds)
  timezone.zena        # TimeZone interface and FixedTimeZone (UTC + fixed offsets)
  zoned.zena           # ZonedDateTime
  parse.zena           # RFC 9557 / ISO 8601 parser
  format.zena          # RFC 9557 / ISO 8601 formatter
  options.zena         # Enums (TimeUnit, Overflow, Disambiguation, RoundingMode) and option records
  calendar.zena        # Opt-in Calendar interface, CalendarDate, and Iso/Gregorian/Buddhist/Japanese calendars
  tz-host-js.zena      # zena-js host glue: IANA TimeZone, Calendar, now*(), formatLocale(), JS Temporal interop
  tz-tzif.zena         # Pure-Zena RFC 8536 TZif v1/v2/v3 + POSIX TZ string parser (TzifTimeZone)
```

Separate opt-in packages (outside `zena:stdlib`, zero cost unless added as dependencies):

- **`zena-lang:tzdata`** (`packages/tzdata`): IANA TZif data with per-zone exports grouped by region (for example, `import { newYork } from 'zena-lang:tzdata/america'`) so RTA retains only the zones a program references, plus dynamic `timeZone(id)` lookup with IANA link aliases.
- **`zena-lang:calendars`** (`packages/calendars`): Pure-Zena `Calendar` implementations (`roc`, `hebrew`, `islamic-civil`, `islamic-tbla`, `persian`, `coptic`, `ethiopic`, `ethioaa`, `indian`) with per-calendar subpath exports for non-JS targets.

---

## Representation Trade-offs: Extension Classes vs Regular and Value Classes

Five types (`Date`, `Time`, `YearMonth`, `MonthDay`, `UtcOffset`) fit in a single `i32` or `i64`. Choosing between an erased `extension class` on a primitive and a regular `final class` (designed to become a `value class` when value classes land) involves distinct trade-offs in Zena's type system.

| Property                                  | `extension class` on `i32` / `i64`                                                                                      | `final class` (today)                                                            | Future `value class`                                                        |
| :---------------------------------------- | :---------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------- | :-------------------------------------------------------------------------- |
| **Stack / register passing**              | Guaranteed unboxed `i32` / `i64` today                                                                                  | 1-field GC struct; SRoA eliminates non-escaping allocations                      | Unboxed scalar(s) in locals, parameters, returns, and flat fields           |
| **Array storage**                         | Flat `(array i32)` / `(array i64)`                                                                                      | `(array (ref $S))`                                                               | Scalarized / parallel arrays                                                |
| **Nullable (`T?` / `T \| null`)**         | Compile error (primitives cannot share a union with `null`)                                                             | Supported (`Date?`, `d?.year`, `d ?? fallback`)                                  | Supported via boxing at the nullable/union boundary                         |
| **Unions and `match`**                    | Compile error for `Date \| YearMonth` (both erase to `i32`), `Date \| DateTime` (primitive + ref), and `Date \| String` | Supported (every class has a distinct runtime tag)                               | Supported (boxes only when placed in a union; non-union paths stay unboxed) |
| **Invariant encapsulation**               | Leaky: `0x7fffffff as Date` forges an invalid date, and `d as i32` exposes bit layout                                   | Airtight: private `#bits: i32` + validating constructor                          | Airtight                                                                    |
| **Interfaces (`Hashable`, `Stringable`)** | Cannot be passed directly as `Stringable` or `Hashable` without `Box<T>`                                                | Implements `Hashable` and `Stringable` directly (same as `BigInt` and `Decimal`) | Implements interfaces directly (boxes only on interface upcast)             |
| **API consistency**                       | Split: `Date?` is an error while `DateTime?` and `Instant?` are valid                                                   | Uniform across every type in `zena:time`                                         | Uniform, with zero allocation on concrete paths                             |

### Decision

1. **Bit-packed `final class`es (future `value class`es) for all calendar and wall-clock types**: `Date`, `Time`, `YearMonth`, `MonthDay`, `UtcOffset`, `DateTime`, `Instant`, `Duration`, and `ZonedDateTime`.
   - Every type is strictly immutable (no `var` fields), implements `Hashable` and `Stringable`, supports `T?` and unions, and encapsulates its invariants.
   - Internally, `Date` stores a single bit-packed `#bits: i32` and `Time` stores a single `#nanos: i64`. Comparisons remain a single integer instruction, and internal kernels pass unboxed `i32`/`i64` values and `inline` tuples so intermediate calculations allocate nothing.
   - When `value class` lands in Zena, changing `final class` to `value class` removes the remaining heap allocation on concrete paths with no API changes.
2. **`extension class on i64` for `Mark` and `TimeSpan`**:
   - Monotonic clock marks (`monotonic()`) and nanosecond spans (`monotonic() - start`, `milliseconds(50)`) run in tight timing and benchmark loops where guaranteed zero allocation today matters most.
   - Every `i64` bit pattern is a valid `Mark` or `TimeSpan`, so `as` casts cannot forge an invalid state.

### Internal Bit Layouts

| Type            | Kind                          | Fields                                                                      | Payload       | Notes                                                                                                                         |
| :-------------- | :---------------------------- | :-------------------------------------------------------------------------- | :------------ | :---------------------------------------------------------------------------------------------------------------------------- |
| `Mark`          | `extension class on i64`      | raw `i64` ns                                                                | 8 B (unboxed) | Monotonic clock reading                                                                                                       |
| `TimeSpan`      | `extension class on i64`      | raw `i64` ns                                                                | 8 B (unboxed) | Signed nanosecond span (±292 years)                                                                                           |
| `Date`          | `final class` → `value class` | `#bits: i32`                                                                | 4 B           | `(year << 9) \| (month << 5) \| day`; signed `i32` `<` is exact chronological order over `[-271821, +275760]`                 |
| `Time`          | `final class` → `value class` | `#nanos: i64`                                                               | 8 B           | Nanoseconds since midnight (`0..86_399_999_999_999`); signed `i64` `<` is exact order; arithmetic is a single `i64` add + mod |
| `YearMonth`     | `final class` → `value class` | `#bits: i32`                                                                | 4 B           | `(year << 4) \| month`; signed `i32` `<` is exact order                                                                       |
| `MonthDay`      | `final class` → `value class` | `#bits: i32`                                                                | 4 B           | `(month << 5) \| day`                                                                                                         |
| `UtcOffset`     | `final class` → `value class` | `#seconds: i32`                                                             | 4 B           | Signed seconds (`-86399..+86399`)                                                                                             |
| `DateTime`      | `final class` → `value class` | `#dateBits: i32`, `#timeNanos: i64`                                         | 12 B          | Stores raw primitives directly (avoids nested object indirection); `.toDate()` / `.toTime()` construct views on demand        |
| `Instant`       | `final class` → `value class` | `#seconds: i64`, `#nanos: i32` (`0..999_999_999`)                           | 12 B          | Matches `wasi:clocks/system-clock@0.3.0` 1-to-1; covers Temporal's full `±10^8` days without `BigInt`                         |
| `Duration`      | `final class` → `value class` | `years..days: i32` (4), `hours..nanoseconds: i64` (6)                       | 64 B          | Preserves Temporal's exact unbalanced fields; all non-zero fields share the same sign                                         |
| `ZonedDateTime` | `final class`                 | `#seconds: i64`, `#nanos: i32`, `#offsetSeconds: i32`, `timeZone: TimeZone` | 16 B + ref    | Caches resolved offset at construction so `.offset` and `.year`..`.nanosecond` do not re-query `timeZone`                     |

**Avoiding `BigInt` overhead**: `Instant` exposes `epochSeconds: i64`, `epochMilliseconds: i64` (fits in `i64` for the entire Temporal range of `±8.64e15` ms), and `subsecondNanoseconds: i32`. `epochNanoseconds(): BigInt` is a separate method; because of RTA, programs that do not call it link zero `BigInt` code. Internal 128-bit arithmetic for `Instant.until()` and `round()` uses `add128`, `sub128`, and `mulWide` from `zena:math` with zero heap allocations.

---

## Calendar and Time Zone Architecture

### ISO 8601 Core with Opt-In Non-ISO Calendars

`Date`, `DateTime`, `YearMonth`, `MonthDay`, and `ZonedDateTime` are ISO 8601 (proleptic Gregorian). Non-ISO calendars are supported via an opt-in `Calendar` interface and `CalendarDate` wrapper (`CalendarDate.fromIso(date, calendar)` / `CalendarDate.fromFields(fields, calendar)`). `zena:time` includes `IsoCalendar`, `GregorianCalendar`, `BuddhistCalendar`, and `JapaneseCalendar`; `zena-lang:calendars` provides additional algorithmic calendars for standalone Wasm targets, and `calendar(id)` on `zena-js` delegates to host JS `Temporal`.

An alternative considered was storing `#calendar: Calendar` on every `Date` and relying on Zena's closed-world devirtualization (`devirt.zena`) and dead-field elimination (`deadfields.zena`) to strip `#calendar` when only `IsoCalendar` is instantiated. While those passes do eliminate `#calendar` in strictly ISO-only binaries, instantiating a single non-ISO calendar anywhere in a program disables single-implementation devirtualization globally, causing every `Date` in the binary to keep the extra field and dispatch dynamically. Separating `CalendarDate` guarantees zero overhead for ISO dates even in mixed programs.

### Time Zones Without Bundled TZDB Bloat

`TimeZone` is a small interface:

```zena
export interface TimeZone {
  id: String { get; }
  offsetNanosAt(instant: Instant): i64;
  possibleInstantsFor(dt: DateTime): inline (i32, Instant | null, Instant | null);
  nextTransition(instant: Instant): Instant | null;
  previousTransition(instant: Instant): Instant | null;
}
```

Built-in implementations in `zena:time` carry zero TZDB data:

- `FixedTimeZone.UTC`: Constant singleton (`+00:00`).
- `FixedTimeZone.fromOffset(offset: UtcOffset)`: Fixed offset (`+05:30`, `-08:00`, etc.).
- `TzifTimeZone.fromBytes(id, bytes)` / `TzifTimeZone.parsePosix(id, rule)`: Pure-Zena RFC 8536 TZif v1/v2/v3 and POSIX TZ evaluator.

IANA time zone resolution varies by target:

| Target                             | IANA Time Zone Source                                                                                                            | Binary Size Cost                                                                                                 |
| :--------------------------------- | :------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------- |
| **`zena-js`**                      | `timeZone(id)` via host JS `Temporal` / `Intl` in `@zena-lang/runtime`                                                           | ~0.5 KB glue, 0 bytes TZDB                                                                                       |
| **`component` / `zena-component`** | 1. `loadTimeZone(id)` reading `$TZDIR` or `/usr/share/zoneinfo` on demand<br>2. Optional `zena-lang:tzdata` embedded zones       | 0 bytes TZDB if using host fs; ~3 KB for TZif parser; per-zone TZif bytes when importing from `zena-lang:tzdata` |
| **`core` / `js`**                  | `FixedTimeZone.UTC` and fixed offsets built in; pass `TzifTimeZone.fromBytes(id, bytes)` or a `zena-lang:tzdata` zone explicitly | 0 bytes TZDB                                                                                                     |

---

## Target Architecture: Hybrid JS Temporal Integration

On `--target zena-js`, core ISO classes (`Date`, `Time`, `YearMonth`, `MonthDay`, `DateTime`, `Instant`, `Duration`, `UtcOffset`) use the same pure-Wasm implementation as all other targets, while heavyweight and host-dependent services delegate to JS `Temporal` and `Intl` through `zena:host:time` in `@zena-lang/runtime`:

- **Wall-clock queries**: `now()`, `systemTimeZoneId()`, `nowZonedDateTime()`, `nowDateTime()`, `nowDate()`, and `nowTime()`.
- **IANA `TimeZone`**: `timeZone(id)` delegates `offsetNanosAt`, `possibleInstantsFor`, `nextTransition`, and `previousTransition` to host JS `Temporal` (falling back to `Intl.DateTimeFormat` when `globalThis.Temporal` is absent).
- **Non-ISO `Calendar`**: `calendar(id)` delegates calendar field projection and arithmetic to host JS `Temporal`.
- **Locale-aware formatting**: `formatLocale(instant, timeZone, locale, options)` delegates to host `Intl.DateTimeFormat`.
- **Explicit JS interop**: `toJsDate`/`fromJsDate`, `toJsInstant`/`fromJsInstant`, `toJsDuration`/`fromJsDuration`, and `toJsZonedDateTime`/`fromJsZonedDateTime` convert between Zena's classes and JS `Temporal.*` `anyref` values at JS API boundaries.

On `--target js` (zero `@zena-lang/runtime` imports), all pure ISO types, `Duration`, `Instant`, `UtcOffset`, `ZonedDateTime`, `TzifTimeZone`, and `CalendarDate` run with zero host imports.

---

## Language Feature Evaluation

### Adopted

- **Optional-field records**: Used for `.with(...)`, options bags (`{ smallestUnit?, largestUnit?, roundingMode?, overflow?, disambiguation? }`), and record-based construction (`Duration.from({ hours: 1, minutes: 30 })`).
- **Builder syntax (`new [Builder.construct]`)**: Built on optional-field records (`desc: { props?: ... }`), giving clean construction for multi-field types without `new` or positional argument noise:
  ```zena
  let dur = Duration { hours: 1, minutes: 30 };
  let dt = DateTime { year: 2026, month: 12, day: 22, hour: 14, minute: 30 };
  let d = Date { year: 2026, month: 12, day: 22 };
  ```
  Omitted on `Instant` and `UtcOffset`, where named constructors (`Instant.fromEpochMilliseconds(ms)`, `UtcOffset.fromSeconds(s)`) are clearer.
- **Operator overloading**:
  - `==`, `!=`, `<`, `<=`, `>`, `>=` on all ordered types (`Date`, `Time`, `YearMonth`, `DateTime`, `Instant`, `ZonedDateTime`, `UtcOffset`). `ZonedDateTime` orders by exact instant (`compareTo`) while `==` checks same instant and same time zone. `MonthDay` and `Duration` implement `==` only.
  - `+`, `-`, and unary `-` for `Instant ± TimeSpan`, `Instant ± Duration`, `Instant - Instant`, `Duration ± Duration`, `-Duration`, and civil `Date`/`Time`/`DateTime` arithmetic using Temporal's default options (`Overflow.Constrain`, default `largestUnit`). `.add(d, opts)` and `.since(other, opts)` handle explicit options.
- **Refinement types on getters**: `IsoYear`, `Month` (`1..12`), `DayOfMonth` (`1..31`), `DayOfWeek` (`1..7`), `DayOfYear` (`1..366`), `Hour` (`0..23`), `Minute` (`0..59`), `Second` (`0..59`), `Millisecond` (`0..999`), `Microsecond` (`0..999`), and `Nanosecond` (`0..999`) as getter return types give callers and `zena check --verify` range facts at zero cost. Constructors accept `i32` and validate at runtime so callers passing computed integers do not need redundant casts.
- **Consistent parsing convention**: `T.parse(text: String): T | null` (matching `BigInt.parse`, `Decimal.parse`, and `URL.parse`) alongside `T.from(text: String): T` throwing `TimeError` with a detailed diagnostic message.
- **Stdlib-aligned enums**: `RoundingMode` uses the same 9 variants as `zena:decimal` (`HalfEven`, `HalfExpand`, `HalfTrunc`, `HalfCeil`, `HalfFloor`, `Ceil`, `Floor`, `Trunc`, `Expand`), alongside `TimeUnit`, `DateUnit`, `DateTimeUnit`, `Overflow`, `Disambiguation`, and `OffsetDisambiguation`.

### Deferred

- **Tagged template literals (`date`...``, `time`...``)**: Unlike `url` (which context-escapes interpolations for security), date/time tags still parse and throw at runtime without compile-time template evaluation, while claiming common identifier names (`date`, `time`, `duration`). Defer unless Zena adds compile-time validation of tagged templates.

---

## Open Follow-ups

- **Hybrid vs. full-JS-wrapper benchmark on `zena-js`**: Measure binary size and runtime performance of the hybrid pure-Wasm ISO + JS host delegation architecture against wrapping JS `Temporal.*` `anyref` objects directly.
- **`value class` migration**: Convert bit-packed `final class`es (`Date`, `Time`, `YearMonth`, `MonthDay`, `UtcOffset`, `DateTime`, `Instant`, `Duration`) to `value class`es once Zena's `value class` feature lands.
