import {describe, it} from 'node:test';
import assert from 'node:assert/strict';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {collectZenaFxUiFiles} from '../lib/zenafx-ui-manifest.js';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const packagesDir = path.resolve(__dirname, '../..');

describe('collectZenaFxUiFiles', () => {
  it('collects workspace manifest, zenafx-ui sources, and zenafx WIT files', async () => {
    const files = await collectZenaFxUiFiles(packagesDir);
    assert.ok(files['/workspace/zena-package.json']);
    assert.ok(files['/workspace/packages/zenafx-ui/zena-package.json']);
    assert.ok(files['/workspace/packages/zenafx-ui/src/index.zena']);
    assert.ok(files['/workspace/packages/zenafx/wit/zenafx.wit']);
    const ws = JSON.parse(files['/workspace/zena-package.json']);
    assert.equal(ws.dependencies['zenafx-ui'].path, './packages/zenafx-ui');
    assert.equal(ws.dependencies.zenafx.wit, './packages/zenafx/wit');
  });
});
