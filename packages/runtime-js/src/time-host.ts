/**
 * `zena:host:time`: JS host time zone, wall clock, locale formatting, and
 * JS `Temporal` interop for `--target zena-js` modules (`stdlib/zena/time/tz-host-js.zena`).
 *
 * Uses native `globalThis.Temporal` when present (Node 26+, modern browsers),
 * with an `Intl.DateTimeFormat` / `Date.now()` fallback for older JS engines.
 */

const NS_PER_SECOND = 1_000_000_000n;
const NO_TRANSITION_SENTINEL = -9223372036854775808n; // I64_MIN

type TemporalLike = {
  Now: {
    instant(): {epochMilliseconds: number; epochNanoseconds: bigint};
    timeZoneId(): string;
  };
  Instant: {
    fromEpochNanoseconds(ns: bigint): {
      toZonedDateTimeISO(tz: string): {
        offsetNanoseconds: number;
        timeZoneId: string;
        getTimeZoneTransition?(dir: 'next' | 'previous'): {
          epochNanoseconds: bigint;
        } | null;
      };
    };
  };
  PlainDate: {
    new (
      year: number,
      month: number,
      day: number,
    ): {
      withCalendar(id: string): {
        calendarId: string;
        era: string | undefined;
        eraYear: number | undefined;
        year: number;
        month: number;
        monthCode: string;
        day: number;
        daysInMonth: number;
        daysInYear: number;
        monthsInYear: number;
        inLeapYear: boolean;
        add(dur: object, opts?: object): {toString(): string};
        until(other: object, opts?: object): {toString(): string};
      };
    };
    from(item: object, opts?: object): {toString(): string};
  };
  PlainTime: new (
    hour: number,
    minute: number,
    second: number,
    ms: number,
    us: number,
    ns: number,
  ) => object;
  PlainDateTime: new (
    year: number,
    month: number,
    day: number,
    hour: number,
    minute: number,
    second: number,
    ms: number,
    us: number,
    ns: number,
  ) => object;
  Duration: new (
    years: number,
    months: number,
    weeks: number,
    days: number,
    hours: number,
    minutes: number,
    seconds: number,
    ms: number,
    us: number,
    ns: number,
  ) => object;
};

function getTemporal(): TemporalLike | undefined {
  return (globalThis as {Temporal?: TemporalLike}).Temporal;
}

function getOffsetNanosIntl(tzId: string, epochSeconds: bigint): bigint {
  const ms = Number(epochSeconds) * 1000;
  const date = new Date(ms);
  const fmt = new Intl.DateTimeFormat('en-US', {
    timeZone: tzId,
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
    hourCycle: 'h23',
  });
  const parts = fmt.formatToParts(date);
  let y = 0,
    m = 1,
    d = 1,
    h = 0,
    min = 0,
    s = 0;
  for (const p of parts) {
    if (p.type === 'year') y = Number(p.value);
    else if (p.type === 'month') m = Number(p.value);
    else if (p.type === 'day') d = Number(p.value);
    else if (p.type === 'hour') h = Number(p.value);
    else if (p.type === 'minute') min = Number(p.value);
    else if (p.type === 'second') s = Number(p.value);
  }
  const asUtcMs = Date.UTC(y, m - 1, d, h, min, s);
  const offsetSecs = Math.round((asUtcMs - ms) / 1000);
  return BigInt(offsetSecs) * NS_PER_SECOND;
}

export const hostTimeImports: Record<string, Function> = {
  wall_now_ms: (): number => {
    const T = getTemporal();
    return T ? T.Now.instant().epochMilliseconds : Date.now();
  },

  system_time_zone_id: (): string => {
    const T = getTemporal();
    if (T) return T.Now.timeZoneId();
    return Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC';
  },

  tz_canonicalize: (id: string): string | null => {
    try {
      const T = getTemporal();
      if (T) {
        return T.Instant.fromEpochNanoseconds(0n).toZonedDateTimeISO(id)
          .timeZoneId;
      }
      return new Intl.DateTimeFormat('en-US', {timeZone: id}).resolvedOptions()
        .timeZone;
    } catch {
      return null;
    }
  },

  tz_offset_nanos: (
    id: string,
    epochSeconds: bigint,
    nanos: number,
  ): bigint => {
    const T = getTemporal();
    if (T) {
      const epochNs = epochSeconds * NS_PER_SECOND + BigInt(nanos);
      const zdt =
        T.Instant.fromEpochNanoseconds(epochNs).toZonedDateTimeISO(id);
      return BigInt(zdt.offsetNanoseconds);
    }
    return getOffsetNanosIntl(id, epochSeconds);
  },

  tz_next_transition_sec: (
    id: string,
    epochSeconds: bigint,
    nanos: number,
  ): bigint => {
    const T = getTemporal();
    if (!T) return NO_TRANSITION_SENTINEL;
    const epochNs = epochSeconds * NS_PER_SECOND + BigInt(nanos);
    const zdt = T.Instant.fromEpochNanoseconds(epochNs).toZonedDateTimeISO(id);
    if (!zdt.getTimeZoneTransition) return NO_TRANSITION_SENTINEL;
    const next = zdt.getTimeZoneTransition('next');
    if (!next) return NO_TRANSITION_SENTINEL;
    return next.epochNanoseconds / NS_PER_SECOND;
  },

  tz_prev_transition_sec: (
    id: string,
    epochSeconds: bigint,
    nanos: number,
  ): bigint => {
    const T = getTemporal();
    if (!T) return NO_TRANSITION_SENTINEL;
    const epochNs = epochSeconds * NS_PER_SECOND + BigInt(nanos);
    const zdt = T.Instant.fromEpochNanoseconds(epochNs).toZonedDateTimeISO(id);
    if (!zdt.getTimeZoneTransition) return NO_TRANSITION_SENTINEL;
    const prev = zdt.getTimeZoneTransition('previous');
    if (!prev) return NO_TRANSITION_SENTINEL;
    return prev.epochNanoseconds / NS_PER_SECOND;
  },

  format_locale: (
    epochSeconds: bigint,
    nanos: number,
    tzId: string,
    locale: string,
  ): string => {
    const ms = Number(epochSeconds) * 1000 + Math.floor(nanos / 1_000_000);
    return new Intl.DateTimeFormat(locale, {
      timeZone: tzId,
      dateStyle: 'medium',
      timeStyle: 'medium',
    }).format(new Date(ms));
  },

  // Explicit JS Temporal.* interop
  to_js_date: (y: number, m: number, d: number): object => {
    const T = getTemporal();
    if (!T) throw new Error('globalThis.Temporal is not available');
    return new T.PlainDate(y, m, d);
  },

  to_js_time: (
    h: number,
    min: number,
    s: number,
    ms: number,
    us: number,
    ns: number,
  ): object => {
    const T = getTemporal();
    if (!T) throw new Error('globalThis.Temporal is not available');
    return new T.PlainTime(h, min, s, ms, us, ns);
  },

  to_js_datetime: (
    y: number,
    m: number,
    d: number,
    h: number,
    min: number,
    s: number,
    ms: number,
    us: number,
    ns: number,
  ): object => {
    const T = getTemporal();
    if (!T) throw new Error('globalThis.Temporal is not available');
    return new T.PlainDateTime(y, m, d, h, min, s, ms, us, ns);
  },

  to_js_instant: (epochSeconds: bigint, nanos: number): object => {
    const T = getTemporal();
    if (!T) throw new Error('globalThis.Temporal is not available');
    return T.Instant.fromEpochNanoseconds(
      epochSeconds * NS_PER_SECOND + BigInt(nanos),
    );
  },

  to_js_zoned: (epochSeconds: bigint, nanos: number, tzId: string): object => {
    const T = getTemporal();
    if (!T) throw new Error('globalThis.Temporal is not available');
    return T.Instant.fromEpochNanoseconds(
      epochSeconds * NS_PER_SECOND + BigInt(nanos),
    ).toZonedDateTimeISO(tzId);
  },

  to_js_duration: (
    years: number,
    months: number,
    weeks: number,
    days: number,
    hours: bigint,
    minutes: bigint,
    seconds: bigint,
    ms: bigint,
    us: bigint,
    ns: bigint,
  ): object => {
    const T = getTemporal();
    if (!T) throw new Error('globalThis.Temporal is not available');
    return new T.Duration(
      years,
      months,
      weeks,
      days,
      Number(hours),
      Number(minutes),
      Number(seconds),
      Number(ms),
      Number(us),
      Number(ns),
    );
  },

  from_js_iso_string: (obj: unknown): string => String(obj),

  // Host JS Temporal Calendar delegation (0 bytes of calendar tables in Wasm)
  cal_canonicalize: (id: string): string | null => {
    try {
      const T = getTemporal();
      if (!T) return null;
      return new T.PlainDate(1970, 1, 1).withCalendar(id).calendarId;
    } catch {
      return null;
    }
  },

  cal_fields_from_iso: (
    calId: string,
    y: number,
    m: number,
    d: number,
  ): string => {
    const T = getTemporal();
    if (!T) throw new Error('globalThis.Temporal is not available');
    const p = new T.PlainDate(y, m, d).withCalendar(calId);
    // Compact tab-separated serialization to avoid per-field host calls:
    // era\teraYear\tyear\tmonth\tmonthCode\tday\tdaysInMonth\tdaysInYear\tmonthsInYear\tinLeapYear
    return [
      p.era ?? '',
      p.eraYear ?? '',
      p.year,
      p.month,
      p.monthCode,
      p.day,
      p.daysInMonth,
      p.daysInYear,
      p.monthsInYear,
      p.inLeapYear ? '1' : '0',
    ].join('\t');
  },

  cal_iso_from_fields: (
    calId: string,
    era: string,
    hasEraYear: number,
    eraYear: number,
    hasYear: number,
    year: number,
    hasMonth: number,
    month: number,
    monthCode: string,
    day: number,
    reject: number,
  ): string => {
    const T = getTemporal();
    if (!T) throw new Error('globalThis.Temporal is not available');
    const bag: Record<string, unknown> = {calendar: calId, day};
    if (era.length > 0) bag.era = era;
    if (hasEraYear !== 0) bag.eraYear = eraYear;
    if (hasYear !== 0) bag.year = year;
    if (hasMonth !== 0) bag.month = month;
    if (monthCode.length > 0) bag.monthCode = monthCode;
    const p = T.PlainDate.from(bag, {
      overflow: reject !== 0 ? 'reject' : 'constrain',
    });
    // Strip [u-ca=...] suffix so Zena's Date.from parses the ISO date part.
    const s = p.toString();
    const bracket = s.indexOf('[');
    return bracket >= 0 ? s.slice(0, bracket) : s;
  },

  cal_date_add: (
    calId: string,
    y: number,
    m: number,
    d: number,
    years: number,
    months: number,
    weeks: number,
    days: number,
    reject: number,
  ): string => {
    const T = getTemporal();
    if (!T) throw new Error('globalThis.Temporal is not available');
    const p = new T.PlainDate(y, m, d)
      .withCalendar(calId)
      .add(
        {years, months, weeks, days},
        {overflow: reject !== 0 ? 'reject' : 'constrain'},
      );
    const s = p.toString();
    const bracket = s.indexOf('[');
    return bracket >= 0 ? s.slice(0, bracket) : s;
  },

  cal_date_until: (
    calId: string,
    y1: number,
    m1: number,
    d1: number,
    y2: number,
    m2: number,
    d2: number,
    largestUnit: number,
  ): string => {
    const T = getTemporal();
    if (!T) throw new Error('globalThis.Temporal is not available');
    const unitNames = ['year', 'month', 'week', 'day'];
    const p1 = new T.PlainDate(y1, m1, d1).withCalendar(calId);
    const p2 = new T.PlainDate(y2, m2, d2).withCalendar(calId);
    return p1
      .until(p2, {largestUnit: unitNames[largestUnit] ?? 'day'})
      .toString();
  },
};
