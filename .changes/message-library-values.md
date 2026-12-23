## compiler

### Added

- A message to a worker can hold the standard library's value classes: `Instant`, `Duration`, `Date`, `Time`, `DateTime`, `YearMonth`, `MonthDay` and `UtcOffset` of `zena:time`, `BigInt` and `Decimal`. Each declares `Sendable`, and a value arrives equal to the one sent. A `ZonedDateTime` cannot be in a message: send its `Instant` and the name of its zone.
