import {suite, test} from 'node:test';
import assert from 'node:assert/strict';
import {instantiate, wrapExports} from '../index.js';
import {compile} from './compile-zena.js';

suite('Runtime - exported global and top-level accessor JS properties', () => {
  test('wraps get:/set: exports as JS getter/setter properties', async () => {
    const res = await instantiate(
      await compile(
        `
        export let version = '1.2.3';
        export var count = 10;

        var rawVolume = 50;
        export volume: i32 {
          get { return rawVolume; }
          set(v) {
            rawVolume = if (v < 0) 0 else if (v > 100) 100 else v;
          }
        }

        var labelBacking = 'initial';
        export label: String {
          get { return labelBacking; }
          set(v) { labelBacking = v; }
        }

        var sinkBacking = 0;
        export sink: i32 {
          set(v) { sinkBacking = v; }
        }
        export function readSink(): i32 {
          return sinkBacking;
        }
      `,
        'js',
      ),
    );
    const instance = res instanceof WebAssembly.Instance ? res : res.instance;
    const e = instance.exports as Record<string, any>;

    // Read-only export let (with JS string conversion)
    assert.equal(e.version, '1.2.3');
    assert.equal(e['get:version'](), '1.2.3');
    assert.throws(() => {
      e.version = '2.0.0';
    }, TypeError);

    // Writable export var
    assert.equal(e.count, 10);
    e.count = 25;
    assert.equal(e.count, 25);
    assert.equal(e['get:count'](), 25);

    // Top-level getter/setter with interception
    assert.equal(e.volume, 50);
    e.volume = 150;
    assert.equal(e.volume, 100);
    e.volume = -20;
    assert.equal(e.volume, 0);

    // String top-level getter/setter
    assert.equal(e.label, 'initial');
    e.label = 'updated';
    assert.equal(e.label, 'updated');

    // Write-only top-level setter
    assert.equal(e.sink, undefined);
    e.sink = 77;
    assert.equal(e.readSink(), 77);
  });

  test('standalone wrapExports defines getter/setter properties', () => {
    let val = 3;
    const raw = {
      'get:x': () => val,
      'set:x': (v: number) => {
        val = v;
      },
      'get:ro': () => 99,
    } as unknown as WebAssembly.Exports;

    const w = wrapExports(raw) as Record<string, any>;
    assert.equal(w.x, 3);
    w.x = 42;
    assert.equal(w.x, 42);
    assert.equal(w.ro, 99);
    assert.throws(() => {
      w.ro = 1;
    }, TypeError);
  });
});
