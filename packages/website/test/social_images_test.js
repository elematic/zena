import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import {describe, it} from 'node:test';
import {
  localSvgSocialPath,
  rasterizeSocialImages,
  socialImageUrlPath,
} from '../lib/social-images.js';

describe('social image rasterization', () => {
  it('rewrites local SVG paths to PNG and leaves other URLs unchanged', () => {
    assert.equal(
      socialImageUrlPath('/images/blog/advent-of-code-2026.svg'),
      '/images/blog/advent-of-code-2026.png',
    );
    assert.equal(
      socialImageUrlPath('/images/blog/photo.jpg'),
      '/images/blog/photo.jpg',
    );
    assert.equal(
      socialImageUrlPath('https://example.com/banner.svg'),
      'https://example.com/banner.svg',
    );
  });

  it('identifies only local SVG paths for rasterization', () => {
    assert.equal(
      localSvgSocialPath('/images/blog/advent-of-code-2026.svg'),
      'images/blog/advent-of-code-2026.svg',
    );
    assert.equal(localSvgSocialPath('/images/blog/photo.png'), null);
    assert.equal(localSvgSocialPath('https://example.com/banner.svg'), null);
  });

  it('rasterizes blog SVG heroes to 1200px-wide PNGs', async () => {
    const tmpDir = await fs.mkdtemp(path.join(os.tmpdir(), 'zena-social-'));
    try {
      const publicDir = new URL('../src/public', import.meta.url).pathname;
      const written = await rasterizeSocialImages(
        ['images/blog/advent-of-code-2026.svg'],
        publicDir,
        tmpDir,
      );
      assert.equal(written.length, 1);

      const png = await fs.readFile(written[0]);
      // PNG signature + IHDR width/height (bytes 16..24, big-endian u32).
      assert.deepEqual(
        png.subarray(0, 8),
        Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
      );
      assert.equal(png.readUInt32BE(16), 1200);
      assert.equal(png.readUInt32BE(20), 675);
    } finally {
      await fs.rm(tmpDir, {recursive: true, force: true});
    }
  });
});
