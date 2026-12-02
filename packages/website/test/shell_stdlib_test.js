import assert from 'node:assert/strict';
import path from 'node:path';
import {describe, it} from 'node:test';
import {fileURLToPath} from 'node:url';
import {collectStdlibFiles} from '../lib/shell-stdlib.js';

const here = path.dirname(fileURLToPath(import.meta.url));
const stdlibDir = path.resolve(here, '../../stdlib/zena');

describe('shell-stdlib manifest generator', () => {
  it('collects stdlib .zena, .json, and .wit files under /stdlib/', async () => {
    const manifest = await collectStdlibFiles(stdlibDir);
    const keys = Object.keys(manifest);
    assert.ok(
      keys.length > 50,
      `expected >50 stdlib files, got ${keys.length}`,
    );
    assert.ok(
      '/stdlib/core/index.zena' in manifest,
      'missing /stdlib/core/index.zena',
    );
    assert.ok(
      keys.some((k) => k.endsWith('.wit')),
      'expected .wit files for component builds',
    );
    for (const key of keys) {
      assert.ok(key.startsWith('/stdlib/'), `unexpected key prefix: ${key}`);
      assert.equal(typeof manifest[key], 'string');
    }
  });
});
