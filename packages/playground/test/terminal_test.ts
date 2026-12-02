import {describe, test} from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {dirname, resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {
  collectWorkFsTextChanges,
  syncProjectFilesToWorkFs,
} from '../lib/zena-terminal.js';

const __dirname = dirname(fileURLToPath(import.meta.url));

class FakeWorkFs {
  #files = new Map<string, Uint8Array>();

  writeFile(path: string, data: Uint8Array | string) {
    this.#files.set(
      path,
      typeof data === 'string' ? new TextEncoder().encode(data) : data,
    );
  }

  readFile(path: string): Uint8Array {
    const val = this.#files.get(path);
    if (!val) throw new Error(`ENOENT: ${path}`);
    return val;
  }

  listFileEntries(): Array<{path: string; size: number}> {
    return [...this.#files.entries()].map(([path, bytes]) => ({
      path,
      size: bytes.byteLength,
    }));
  }
}

describe('<zena-terminal> playground integration', () => {
  test('zena-terminal keeps zero static imports of zenafx-web', () => {
    const src = readFileSync(
      resolve(__dirname, '../lib/zena-terminal.js'),
      'utf8',
    );
    assert.equal(src.includes('zenafx-web'), false);
  });

  test('syncs project files to /work and collects text edits back while skipping .wasm binaries', () => {
    const fs = new FakeWorkFs();
    const projectFiles = {'main.zena': 'export let main = () => 1;\n'};

    assert.equal(syncProjectFilesToWorkFs(projectFiles, fs), true);
    assert.equal(syncProjectFilesToWorkFs(projectFiles, fs), false);
    assert.equal(
      new TextDecoder().decode(fs.readFile('/work/main.zena')),
      'export let main = () => 1;\n',
    );

    // Simulate shell writing a new text file, editing main.zena, and producing a .wasm binary.
    fs.writeFile('/work/main.zena', 'export let main = () => 2;\n');
    fs.writeFile('/work/notes.txt', 'created in shell\n');
    fs.writeFile('/work/app.wasm', new Uint8Array([0x00, 0x61, 0x73, 0x6d]));

    const updates = collectWorkFsTextChanges(fs, projectFiles);
    assert.deepStrictEqual(
      updates.sort((a, b) => a.name.localeCompare(b.name)),
      [
        {name: 'main.zena', content: 'export let main = () => 2;\n'},
        {name: 'notes.txt', content: 'created in shell\n'},
      ],
    );
  });
});
