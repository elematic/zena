# `zena-lang:tzdata`

Opt-in IANA Time Zone Database (RFC 8536 TZif) for `zena:time`, designed for standalone WASI and core Wasm modules that do not read `/usr/share/zoneinfo`.

## Per-zone tree-shaken imports

Import individual zone functions from region subpaths so unused zones are eliminated from the compiled Wasm binary:

```zena
import { Instant, ZonedDateTime } from 'zena:time';
import { newYork } from 'zena-lang:tzdata/america';
import { tokyo } from 'zena-lang:tzdata/asia';

let instant = Instant.from('2026-07-04T16:00:00Z');
let nyc = ZonedDateTime.fromInstant(instant, newYork());
let jst = ZonedDateTime.fromInstant(instant, tokyo());
```

Available region subpaths: `africa`, `america`, `antarctica`, `asia`, `atlantic`, `australia`, `etc`, `europe`, `indian`, `pacific`.

## Dynamic lookup

When time zone identifiers come from runtime input, use `timeZone(id)` from the package root. This retains all bundled zones and resolves legacy IANA link aliases (such as `US/Eastern`, `Asia/Calcutta`, `Europe/Kiev`, and `UTC`):

```zena
import { ZonedDateTime } from 'zena:time';
import { timeZone } from 'zena-lang:tzdata';

let zdt = ZonedDateTime.from('2026-07-04T12:00:00-04:00[America/New_York]', timeZone);
```

## Regenerating

Regenerate `src/*.zena` from the system's IANA zoneinfo directory (`$TZDIR` or `/usr/share/zoneinfo`):

```bash
node packages/tzdata/scripts/generate.mjs
```
