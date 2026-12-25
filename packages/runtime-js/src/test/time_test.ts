/**
 * zena:time on a JS host.
 *
 * The component side is covered by tests/language/execution/async/,
 * which runs under wasmtime. This covers the other entry: the same Zena
 * program, compiled with --target js, parking on the runtime's `time`
 * imports instead of `wasi:clocks`.
 *
 * The host never waits: its clock schedules a `setTimeout` that pings
 * `__zena_drain`, and the drain unwinds in between. Both halves of that
 * matter and both are asserted — the observable results match the
 * component target exactly, and the JS event loop keeps running
 * throughout.
 */
import {suite, test} from 'node:test';
import assert from 'node:assert';

import {compile} from './compile-zena.js';
import {
  instantiate,
  createTimeHost,
  createStringReader,
  run,
} from '../index.js';

const run_ = async (source: string) => {
  const wasm = await compile(source);
  const result = await instantiate(wasm);
  const instance =
    (result as {instance?: WebAssembly.Instance}).instance ??
    (result as WebAssembly.Instance);
  // run() drives the split entry: start the program, let the event loop
  // deliver each wake, then read the result.
  return () => run(instance) as Promise<number>;
};

suite('Runtime - zena:time host integration', () => {
  test('timers complete in deadline order, not call order', async () => {
    const main = await run_(`
      import { Future, drainMicrotasks } from 'zena:async';
      import { sleep, milliseconds } from 'zena:time';

      var log = 0;
      let mark = (n: i32): void => {
        log = log * 10 + n;
      };

      let after = async (ms: i64, n: i32): Future<void> => {
        await sleep(milliseconds(ms));
        mark(n);
      };

      export async function main(): Future<i32> {
        // Armed out of order on purpose.
        let c = after(60, 3);
        let a = after(20, 1);
        let d = after(80, 4);
        let b = after(40, 2);
        await d;
        if (!a.isCompleted || !b.isCompleted || !c.isCompleted) {
          return 0 - 2;
        }
        return log;
      }
    `);
    assert.strictEqual(await main(), 1234);
  });

  // What an embedder with its own output pane does — the playground's
  // worker being the one in this repo. It overrides `console`'s string
  // methods and leaves every other import to instantiate(), which is the
  // only way it gets `time` at all: a hand-rolled import object that
  // forgets it fails to instantiate the moment a program calls sleep().
  test('an embedder sees output from both sides of an await', async () => {
    const wasm = await compile(`
      import { sleep, milliseconds } from 'zena:time';

      export async function main() {
        console.log('A');
        await sleep(milliseconds(20));
        console.log('B');
      }
    `);

    const logs: string[] = [];
    let exports: WebAssembly.Exports | undefined;
    const result = await instantiate(wasm, {
      console: {
        log_string: (strRef: unknown, length: number) => {
          logs.push(createStringReader(exports!)(strRef, length));
        },
      },
    });
    const instance =
      (result as {instance?: WebAssembly.Instance}).instance ??
      (result as WebAssembly.Instance);
    exports = instance.exports;

    // 'B' is on the far side of a timer, so it arrives because run()
    // drives the event loop — not because main() returned.
    assert.deepStrictEqual(logs, []);
    await run(instance);
    assert.deepStrictEqual(logs, ['A', 'B']);
  });

  // zena:task's timeout cancels the timer when the work wins. run() waits
  // for every outstanding timer, so one left armed would hold it to the
  // full budget.
  test("a timeout's timer is cleared when the work wins", async () => {
    const main = await run_(`
      import { Future } from 'zena:async';
      import { timeout } from 'zena:task';
      import { milliseconds } from 'zena:time';

      export async function main(): Future<i32> {
        return await timeout<i32>(milliseconds(20000), async (): Future<i32> => 7)();
      }
    `);
    const start = performance.now();
    assert.strictEqual(await main(), 7);
    assert.ok(
      performance.now() - start < 5000,
      `run() waited ${Math.round(performance.now() - start)} ms for a cancelled timer`,
    );
  });

  test('sleep(0) is still asynchronous', async () => {
    const main = await run_(`
      import { Future } from 'zena:async';
      import { sleep, milliseconds } from 'zena:time';

      var log = 0;
      let mark = (n: i32): void => {
        log = log * 10 + n;
      };

      let zero = async (): Future<void> => {
        await sleep(milliseconds(0));
        mark(9);
      };

      export async function main(): Future<i32> {
        let f = zero();
        // Runs before the awaited sleep resumes, despite the 0 delay.
        mark(8);
        await f;
        return log;
      }
    `);
    assert.strictEqual(await main(), 89);
  });

  test('sleep actually waits', async () => {
    const main = await run_(`
      import { Future } from 'zena:async';
      import { sleep, monotonic, milliseconds } from 'zena:time';
      import { div } from 'zena:math';

      export async function main(): Future<i32> {
        let start = monotonic() as i64;
        await sleep(milliseconds(50));
        let now = monotonic() as i64;
        // Report elapsed milliseconds, floored.
        let perMs: i64 = 1000000;
        return div(now - start, perMs) as i32;
      }
    `);
    const wallStart = Date.now();
    const reported = await main();
    const wallElapsed = Date.now() - wallStart;

    // Lower bounds only. An upper bound would be flaky under load, and
    // the guarantee sleep() makes is "at least this long" anyway.
    assert.ok(
      reported >= 45,
      `zena reported ${reported}ms elapsed for a 50ms sleep`,
    );
    assert.ok(
      wallElapsed >= 45,
      `only ${wallElapsed}ms of wall clock passed for a 50ms sleep — ` +
        'the timer did not actually delay anything',
    );
  });

  test('the event loop keeps running while wasm sleeps', async () => {
    const main = await run_(`
      import { Future } from 'zena:async';
      import { sleep, milliseconds } from 'zena:time';

      export async function main(): Future<i32> {
        await sleep(milliseconds(80));
        return 7;
      }
    `);

    // The whole point: JS work scheduled during the sleep must run. If
    // the host blocked instead of unwinding, this counter would stay 0.
    // The 10ms interval is armed before main() arms the 80ms sleep, so
    // Node's timer queue delivers at least one tick before the sleep
    // resolves even if the OS pauses the process for >80ms (setInterval
    // does not catch up missed ticks, so requiring >= 2 flakes under load).
    let ticks = 0;
    const interval = setInterval(() => {
      ticks += 1;
    }, 10);
    const result = await main();
    clearInterval(interval);

    assert.strictEqual(result, 7);
    assert.ok(
      ticks >= 1,
      `the event loop ticked ${ticks} times during an 80ms sleep — ` +
        'the host blocked instead of unwinding the drain',
    );
  });

  test('createTimeHost reports idle only once timers have elapsed', async () => {
    // No instance behind it: the timer never gets to complete anything,
    // which is fine here — what is under test is the outstanding-work
    // accounting `run()` waits on, not the completion itself.
    const host = createTimeHost(() => undefined);
    const now = host.imports['now_ms'] as () => number;
    const sleepMs = host.imports['sleep_ms'] as (
      handle: number,
      ms: number,
    ) => void;

    assert.ok(typeof now() === 'number', 'now_ms must return a number');

    // Idle immediately when nothing is scheduled.
    await host.idle();

    sleepMs(1, 30);
    let settled = false;
    const waiting = host.idle().then(
      () => {
        settled = true;
      },
      () => {
        // Completing into a module that does not exist fails, and that
        // failure is reported through idle(). Either way it is no longer
        // outstanding, which is what this asserts.
        settled = true;
      },
    );
    assert.strictEqual(settled, false, 'idle resolved with a timer pending');
    await waiting;
    assert.strictEqual(settled, true);
  });

  test('IANA TimeZone delegates DST transitions to host JS Temporal', async () => {
    const main = await run_(`
      import {
        DateTime, Disambiguation, Duration, ZonedDateTime, timeZone,
      } from 'zena:time';

      export function main(): i32 {
        let ny = timeZone('America/New_York');
        if (ny == null) return -1;

        // 2026-03-08 02:30 is a spring-forward gap in America/New_York (EST -> EDT).
        let gap = ZonedDateTime.fromDateTime(
          new DateTime(2026, 3, 8, 2, 30, 0),
          ny,
          Disambiguation.Compatible
        );
        if (gap.toString() != '2026-03-08T03:30:00-04:00[America/New_York]') return -2;
        if (gap.hoursInDay != 23.0) return -3;

        // 2026-11-01 01:30 is a fall-back fold (EDT -> EST).
        let earlier = ZonedDateTime.fromDateTime(
          new DateTime(2026, 11, 1, 1, 30, 0),
          ny,
          Disambiguation.Earlier
        );
        let later = ZonedDateTime.fromDateTime(
          new DateTime(2026, 11, 1, 1, 30, 0),
          ny,
          Disambiguation.Later
        );
        if (earlier.offset != '-04:00') return -4;
        if (later.offset != '-05:00') return -5;
        if ((later - earlier).hours != (1 as i64)) return -6;
        if (earlier.hoursInDay != 25.0) return -7;

        // Calendar +1 day across spring forward keeps wall clock (23 elapsed hours).
        let beforeSpring = ZonedDateTime.fromDateTime(new DateTime(2026, 3, 7, 12, 0, 0), ny);
        let afterSpring = beforeSpring + Duration { days: 1 };
        if (afterSpring.hour as i32 != 12) return -8;
        if ((afterSpring - beforeSpring).hours != (23 as i64)) return -9;

        return 1;
      }
    `);
    assert.strictEqual(await main(), 1);
  });

  test('now() reads JS host wall clock and system timezone', async () => {
    const main = await run_(`
      import { now, systemTimeZoneId, nowZonedDateTime } from 'zena:time';

      export function main(): i32 {
        let inst = now();
        if (inst.epochSeconds <= (1577836800 as i64)) return -1;
        let tzId = systemTimeZoneId();
        if (tzId.length == 0) return -2;
        let zdt = nowZonedDateTime();
        if ((zdt.year as i32) < 2020) return -3;
        return 1;
      }
    `);
    assert.strictEqual(await main(), 1);
  });

  test('JS Temporal interop round-trips Date, Instant, Duration, and ZonedDateTime', async () => {
    const main = await run_(`
      import {
        Date, Duration, Instant, ZonedDateTime, timeZone,
        toJsDate, fromJsDate, toJsInstant, fromJsInstant,
        toJsDuration, fromJsDuration, toJsZonedDateTime, fromJsZonedDateTime,
      } from 'zena:time';

      export function main(): i32 {
        let d = new Date(2026, 12, 22);
        if (fromJsDate(toJsDate(d)) != d) return -1;

        let inst = Instant.from('2026-12-22T12:58:37.123456789Z');
        if (fromJsInstant(toJsInstant(inst)) != inst) return -2;

        let dur = Duration { hours: 2, minutes: 30, seconds: 15 };
        if (fromJsDuration(toJsDuration(dur)) != dur) return -3;

        let ny = timeZone('America/New_York');
        if (ny == null) return -4;
        let zdt = ZonedDateTime.fromInstant(inst, ny);
        if (fromJsZonedDateTime(toJsZonedDateTime(zdt)) != zdt) return -5;

        return 1;
      }
    `);
    assert.strictEqual(await main(), 1);
  });

  test('pure --target js executes zena:time with zero host imports', async () => {
    const wasm = await compile(
      `
        import { Date, Duration, Instant, FixedTimeZone, ZonedDateTime } from 'zena:time';

        export function main(): i32 {
          let d = Date.from('2026-01-31') + Duration { months: 1 };
          if (d.toString() != '2026-02-28') return -1;
          let zdt = ZonedDateTime.fromInstant(Instant.EPOCH, FixedTimeZone.UTC);
          if (zdt.toString() != '1970-01-01T00:00:00+00:00[UTC]') return -2;
          return d.dayOfYear as i32;
        }
      `,
      'js',
    );
    const {instance} = await WebAssembly.instantiate(wasm as BufferSource, {}, {
      builtins: ['js-string'],
      importedStringConstants: '_',
    } as any);
    assert.strictEqual((instance.exports.main as () => number)(), 59);
  });

  test('calendar(id) delegates non-ISO calendars to host JS Temporal', async () => {
    const main = await run_(`
      import { CalendarDate, Date, Duration, calendar } from 'zena:time';

      export function main(): i32 {
        let hebrew = calendar('hebrew');
        if (hebrew == null) return -1;

        // 2026-09-12 is 1 Tishrei 5787 (Rosh Hashanah) in the Hebrew calendar.
        let rh = CalendarDate.fromIso(new Date(2026, 9, 12), hebrew);
        if (rh.year != 5787) return -2;
        if (rh.month != 1) return -3;
        if (rh.day != 1) return -4;

        let fromHebrew = CalendarDate.fromFields(
          { year: 5787, monthCode: 'M01', day: 1 },
          hebrew
        );
        if (fromHebrew.toIsoDate() != new Date(2026, 9, 12)) return -5;

        let nextYear = rh + Duration { years: 1 };
        if (nextYear.year != 5788) return -6;
        if (nextYear.day != 1) return -7;

        let unknown = calendar('not-a-calendar');
        if (unknown != null) return -8;

        return 1;
      }
    `);
    assert.strictEqual(await main(), 1);
  });
});
