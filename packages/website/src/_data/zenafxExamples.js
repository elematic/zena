import {readFile} from 'node:fs/promises';
import path from 'node:path';
import {fileURLToPath} from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const examplesDir = path.resolve(__dirname, '../../../../examples/zenafx');

const DEMOS = [
  {id: 'button', label: 'Button'},
  {id: 'counter', label: 'Counter'},
  {id: 'widgets', label: 'Widgets'},
  {id: 'input', label: 'Input'},
  {id: 'styles', label: 'Styles'},
  {id: 'disclosure', label: 'Disclosure'},
];

export default async function () {
  return Promise.all(
    DEMOS.map(async ({id, label}) => {
      const code = await readFile(
        path.join(examplesDir, id, 'main.zena'),
        'utf8',
      );
      return {id, label, code};
    }),
  );
}
