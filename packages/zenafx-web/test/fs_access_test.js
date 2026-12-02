/**
 * Unit tests for `FileSystemAccessBackend`, `DynamicFsBackend`, and
 * `MemoryFileSystem` change notifications.
 */

import assert from 'node:assert/strict';
import {describe, it} from 'node:test';

import {
  DynamicFsBackend,
  FileSystemAccessBackend,
  FsError,
  MemoryFileSystem,
  WasiFsError,
} from '../src/index.js';

const encoder = new TextEncoder();
const decoder = new TextDecoder();

const domErr = (name, message) => {
  const err = new Error(message);
  err.name = name;
  return err;
};

/**
 * Spec-faithful in-memory mock of the browser File System Access API
 * (`FileSystemDirectoryHandle` / `FileSystemFileHandle`).
 */
const createMockDirHandle = (name, initial = {}) => {
  /** @type {Map<string, any>} */
  const children = new Map();

  const makeFileHandle = (fileName, bytes = new Uint8Array(0)) => {
    let data = new Uint8Array(bytes).slice();
    let lastModified = Date.now();
    return {
      kind: 'file',
      name: fileName,
      async getFile() {
        return {
          size: data.length,
          lastModified,
          async arrayBuffer() {
            return data.slice().buffer;
          },
        };
      },
      async createWritable() {
        const chunks = [];
        return {
          async write(chunk) {
            chunks.push(new Uint8Array(chunk).slice());
          },
          async close() {
            let total = 0;
            for (const c of chunks) total += c.length;
            const next = new Uint8Array(total);
            let off = 0;
            for (const c of chunks) {
              next.set(c, off);
              off += c.length;
            }
            data = next;
            lastModified = Date.now();
          },
          async abort() {},
        };
      },
    };
  };

  const dirHandle = {
    kind: 'directory',
    name,
    async getDirectoryHandle(childName, options = {}) {
      const existing = children.get(childName);
      if (existing) {
        if (existing.kind !== 'directory') {
          throw domErr('TypeMismatchError', `${childName} is not a directory`);
        }
        return existing;
      }
      if (options.create) {
        const sub = createMockDirHandle(childName);
        children.set(childName, sub);
        return sub;
      }
      throw domErr('NotFoundError', `${childName} not found`);
    },
    async getFileHandle(childName, options = {}) {
      const existing = children.get(childName);
      if (existing) {
        if (existing.kind !== 'file') {
          throw domErr('TypeMismatchError', `${childName} is not a file`);
        }
        return existing;
      }
      if (options.create) {
        const fh = makeFileHandle(childName);
        children.set(childName, fh);
        return fh;
      }
      throw domErr('NotFoundError', `${childName} not found`);
    },
    async removeEntry(childName, options = {}) {
      const existing = children.get(childName);
      if (!existing) {
        throw domErr('NotFoundError', `${childName} not found`);
      }
      if (existing.kind === 'directory' && !options.recursive) {
        const entries = [];
        for await (const e of existing.entries()) entries.push(e);
        if (entries.length > 0) {
          throw domErr('InvalidModificationError', `${childName} is not empty`);
        }
      }
      children.delete(childName);
    },
    async *entries() {
      for (const [k, v] of children.entries()) {
        yield [k, v];
      }
    },
  };

  for (const [k, v] of Object.entries(initial)) {
    if (typeof v === 'string' || v instanceof Uint8Array) {
      children.set(
        k,
        makeFileHandle(k, typeof v === 'string' ? encoder.encode(v) : v),
      );
    } else if (v && typeof v === 'object') {
      children.set(k, createMockDirHandle(k, v));
    }
  }

  return dirHandle;
};

describe('FileSystemAccessBackend', () => {
  it('supports stat, readDir, readFile, writeFile, writeAt, mkdir, rename, unlink, rmdir', async () => {
    const root = createMockDirHandle('my-project', {
      'README.md': '# Hello\n',
      src: {'main.zena': 'export function main() {}\n'},
    });
    const backend = new FileSystemAccessBackend(root, {mountRoot: '/local'});
    let changes = 0;
    backend.onChange(() => {
      changes += 1;
    });

    assert.equal(backend.name, 'my-project');
    assert.deepEqual(await backend.readDir('/local'), [
      {name: 'README.md', type: 'file'},
      {name: 'src', type: 'directory'},
    ]);

    const st = await backend.stat('/local/README.md');
    assert.equal(st.type, 'file');
    assert.equal(st.size, 8);
    assert.equal(
      decoder.decode(await backend.readFile('/local/README.md')),
      '# Hello\n',
    );

    await backend.mkdir('/local/out');
    await backend.writeFile('/local/out/a.txt', encoder.encode('hello'));
    await backend.writeAt('/local/out/a.txt', 5, encoder.encode(' world'));
    assert.equal(
      decoder.decode(await backend.readFile('/local/out/a.txt')),
      'hello world',
    );

    await backend.rename('/local/out/a.txt', '/local/out/b.txt');
    await assert.rejects(
      () => backend.stat('/local/out/a.txt'),
      (e) => e instanceof WasiFsError && e.code === FsError.NO_ENTRY,
    );
    assert.equal(
      decoder.decode(await backend.readFile('/local/out/b.txt')),
      'hello world',
    );

    await assert.rejects(
      () => backend.rmdir('/local/out'),
      (e) => e instanceof WasiFsError && e.code === FsError.NOT_EMPTY,
    );
    await backend.unlink('/local/out/b.txt');
    await backend.rmdir('/local/out');
    assert.ok(changes >= 5);
  });

  it('rejects writes when readOnly is true', async () => {
    const root = createMockDirHandle('ro', {'a.txt': 'hi'});
    const backend = new FileSystemAccessBackend(root, {
      mountRoot: '/local',
      readOnly: true,
    });
    await assert.rejects(
      () => backend.writeFile('/local/b.txt', encoder.encode('no')),
      (e) => e instanceof WasiFsError && e.code === FsError.READ_ONLY,
    );
  });
});

describe('DynamicFsBackend & MemoryFileSystem.onChange', () => {
  it('hot-swaps backends live and forwards change notifications', async () => {
    const dyn = new DynamicFsBackend('/local');
    let events = 0;
    dyn.onChange(() => {
      events += 1;
    });

    assert.equal(dyn.isMounted, false);
    assert.equal((await dyn.stat('/local')).type, 'directory');
    assert.deepEqual(await dyn.readDir('/local'), []);
    await assert.rejects(
      () => dyn.writeFile('/local/a.txt', encoder.encode('x')),
      (e) => e instanceof WasiFsError && e.code === FsError.READ_ONLY,
    );

    const mfs = new MemoryFileSystem({'/local/hello.txt': 'from-disk'});
    dyn.mount(mfs, 'demo-folder');
    assert.equal(dyn.isMounted, true);
    assert.equal(dyn.label, 'demo-folder');
    assert.deepEqual(await dyn.readDir('/local'), [
      {name: 'hello.txt', type: 'file'},
    ]);

    await dyn.writeFile('/local/new.txt', encoder.encode('saved'));
    assert.equal(mfs.readTextSync('/local/new.txt'), 'saved');
    assert.equal(mfs.listFileEntries().length, 2);

    dyn.unmount();
    assert.equal(dyn.isMounted, false);
    assert.deepEqual(await dyn.readDir('/local'), []);
    assert.ok(events >= 3);
  });
});
