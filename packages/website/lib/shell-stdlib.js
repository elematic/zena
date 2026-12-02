import {mkdir, readdir, readFile, writeFile} from 'node:fs/promises';
import path from 'node:path';

const INCLUDED_EXTENSIONS = new Set(['.zena', '.json', '.wit']);

/**
 * Collect every `.zena`, `.json`, and `.wit` file under `stdlibDir` into a
 * sorted `{ "/stdlib/...": string }` map suitable for mounting into the
 * browser shell's virtual filesystem.
 *
 * @param {string} stdlibDir
 * @param {string} [guestPrefix]
 * @returns {Promise<Record<string, string>>}
 */
export const collectStdlibFiles = async (
  stdlibDir,
  guestPrefix = '/stdlib',
) => {
  const entries = await readdir(stdlibDir, {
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
    const rel = path.relative(stdlibDir, fullPath).split(path.sep).join('/');
    files.push([`${guestPrefix}/${rel}`, fullPath]);
  }
  files.sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));

  /** @type {Record<string, string>} */
  const manifest = {};
  const contents = await Promise.all(
    files.map(([, fullPath]) => readFile(fullPath, 'utf8')),
  );
  for (let i = 0; i < files.length; i++) {
    manifest[files[i][0]] = contents[i];
  }
  return manifest;
};

/**
 * Generate `_site/demos/shell/stdlib.json` from `stdlibDir`.
 *
 * @param {string} stdlibDir
 * @param {string} outPath
 * @returns {Promise<number>} Number of files written into the manifest.
 */
export const writeShellStdlibManifest = async (stdlibDir, outPath) => {
  const manifest = await collectStdlibFiles(stdlibDir);
  await mkdir(path.dirname(outPath), {recursive: true});
  await writeFile(outPath, JSON.stringify(manifest));
  return Object.keys(manifest).length;
};
