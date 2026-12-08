import {readdir, readFile} from 'node:fs/promises';
import path from 'node:path';
import {fileURLToPath} from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const aocDir = path.resolve(__dirname, '../_includes/aoc-2026');

export default async function () {
  const entries = await readdir(aocDir);
  const files = {};
  for (const name of entries) {
    if (name.endsWith('.zena')) {
      const key = name.slice(0, -'.zena'.length);
      files[key] = (await readFile(path.join(aocDir, name), 'utf8')).trimEnd();
    }
  }
  return files;
}
