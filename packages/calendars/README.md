# `zena-lang:calendars`

Opt-in pure-Zena `Calendar` implementations for `zena:time`, designed for standalone WASI and core Wasm targets where JS `Temporal` host delegation is not available.

## Included calendars

| Identifier      | Class                  | Subpath                        |
| --------------- | ---------------------- | ------------------------------ |
| `coptic`        | `CopticCalendar`       | `zena-lang:calendars/coptic`   |
| `ethiopic`      | `EthiopicCalendar`     | `zena-lang:calendars/ethiopic` |
| `ethioaa`       | `EthioaaCalendar`      | `zena-lang:calendars/ethiopic` |
| `hebrew`        | `HebrewCalendar`       | `zena-lang:calendars/hebrew`   |
| `indian`        | `IndianCalendar`       | `zena-lang:calendars/indian`   |
| `islamic-civil` | `IslamicCivilCalendar` | `zena-lang:calendars/islamic`  |
| `islamic-tbla`  | `IslamicTblaCalendar`  | `zena-lang:calendars/islamic`  |
| `persian`       | `PersianCalendar`      | `zena-lang:calendars/persian`  |
| `roc`           | `RocCalendar`          | `zena-lang:calendars/roc`      |

## Usage

Import a single calendar from its subpath so unused calendars are tree-shaken out of the compiled Wasm binary:

```zena
import { CalendarDate, Date } from 'zena:time';
import { HebrewCalendar } from 'zena-lang:calendars/hebrew';

let d = CalendarDate.fromIso(new Date(2026, 9, 12), HebrewCalendar.INSTANCE);
// d.year == 5787, d.monthCode == 'M01', d.day == 1
```

Or look up any supported calendar (including the built-in `iso8601`, `gregory`, `buddhist`, and `japanese` calendars) dynamically:

```zena
import { calendar } from 'zena-lang:calendars';

let cal = calendar('persian');
```
