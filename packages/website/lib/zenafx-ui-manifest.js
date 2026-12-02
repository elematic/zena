import {mkdir, readdir, readFile, writeFile} from 'node:fs/promises';
import path from 'node:path';

const INCLUDED_EXTENSIONS = new Set(['.zena', '.json', '.wit']);

async function collectTree(srcDir, guestPrefix, manifest) {
  const entries = await readdir(srcDir, {
    withFileTypes: true,
    recursive: true,
  });
  /** @type {Array<[string, string]>} */
  const files = [];
  for (const entry of entries) {
    if (!entry.isFile()) continue;
    const ext = path.extname(entry.name);
    if (!INCLUDED_EXTENSIONS.has(ext)) continue;
    const fullPath = path.join(entry.parentPath ?? entry.path, entry.name);
    const rel = path.relative(srcDir, fullPath).split(path.sep).join('/');
    files.push([`${guestPrefix}/${rel}`, fullPath]);
  }
  files.sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
  const contents = await Promise.all(
    files.map(([, fullPath]) => readFile(fullPath, 'utf8')),
  );
  for (let i = 0; i < files.length; i++) {
    manifest[files[i][0]] = contents[i];
  }
}

/**
 * Collects the virtual workspace manifest needed to compile ZenaFX UI apps
 * inside `<zena-playground zenafx>` (`zenafx-ui` + `zenafx` WIT).
 *
 * @param {string} packagesDir Path to the repository's `packages/` directory.
 * @returns {Promise<Record<string, string>>}
 */
export const collectZenaFxUiFiles = async (packagesDir) => {
  /** @type {Record<string, string>} */
  const manifest = {
    '/workspace/zena-package.json': JSON.stringify(
      {
        dependencies: {
          zenafx: {wit: './packages/zenafx/wit'},
          'zenafx-ui': {path: './packages/zenafx-ui'},
        },
      },
      null,
      2,
    ),
  };

  manifest['/workspace/packages/zenafx-ui/zena-package.json'] = await readFile(
    path.join(packagesDir, 'zenafx-ui/zena-package.json'),
    'utf8',
  );
  await collectTree(
    path.join(packagesDir, 'zenafx-ui/src'),
    '/workspace/packages/zenafx-ui/src',
    manifest,
  );
  await collectTree(
    path.join(packagesDir, 'zenafx/wit'),
    '/workspace/packages/zenafx/wit',
    manifest,
  );
  return manifest;
};

/**
 * Writes `_site/demos/zenafx/zenafx-ui.json` for `<zena-playground zenafx>`.
 *
 * @param {string} packagesDir
 * @param {string} outPath
 * @returns {Promise<number>} Number of files written into the manifest.
 */
export const writeZenaFxUiManifest = async (packagesDir, outPath) => {
  const manifest = await collectZenaFxUiFiles(packagesDir);
  await mkdir(path.dirname(outPath), {recursive: true});
  await writeFile(outPath, JSON.stringify(manifest));
  return Object.keys(manifest).length;
};
