import {initWasm, Resvg} from '@resvg/resvg-wasm';
import fs from 'node:fs/promises';
import {createRequire} from 'node:module';
import path from 'node:path';
import {fileURLToPath} from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const packageDir = path.join(__dirname, '..');
const repoRoot = path.join(packageDir, '..', '..');
const require = createRequire(import.meta.url);

const SOCIAL_IMAGE_WIDTH = 1200;

const FONT_PATHS = [
  path.join(
    repoRoot,
    'node_modules/@radica/base/fonts/Open Sans/Open_Sans/static/OpenSans/OpenSans-Regular.ttf',
  ),
  path.join(
    repoRoot,
    'node_modules/@radica/base/fonts/Open Sans/Open_Sans/static/OpenSans/OpenSans-SemiBold.ttf',
  ),
  path.join(
    repoRoot,
    'node_modules/@radica/base/fonts/Open Sans/Open_Sans/static/OpenSans/OpenSans-Bold.ttf',
  ),
  path.join(
    repoRoot,
    'node_modules/@radica/base/fonts/Open Sans/Open_Sans/static/OpenSans/OpenSans-ExtraBold.ttf',
  ),
  path.join(repoRoot, 'packages/zenafx-web/fonts/DejaVuSansMono.ttf'),
];

let initPromise;
let fontBuffersPromise;

const ensureWasm = () => {
  if (!initPromise) {
    const wasmPath = require.resolve('@resvg/resvg-wasm/index_bg.wasm');
    initPromise = fs.readFile(wasmPath).then((bytes) => initWasm(bytes));
  }
  return initPromise;
};

const loadFontBuffers = () => {
  if (!fontBuffersPromise) {
    fontBuffersPromise = Promise.all(
      FONT_PATHS.map((fontPath) => fs.readFile(fontPath)),
    );
  }
  return fontBuffersPromise;
};

/**
 * Maps a local `.svg` hero/social image path to the `.png` path emitted by
 * `rasterizeSocialImages`. External URLs and non-SVG paths pass through
 * unchanged.
 */
export const socialImageUrlPath = (imagePath) => {
  if (typeof imagePath !== 'string' || !imagePath) return '';
  if (/^https?:\/\//i.test(imagePath)) return imagePath;
  const match = imagePath.match(/^([^?#]+)\.svg([?#].*)?$/i);
  if (!match) return imagePath;
  return `${match[1]}.png${match[2] ?? ''}`;
};

/**
 * Returns the clean site-relative path (without leading slash or query/hash)
 * if `imagePath` is a local `.svg` that needs rasterization, or `null`.
 */
export const localSvgSocialPath = (imagePath) => {
  if (typeof imagePath !== 'string' || !imagePath) return null;
  if (/^https?:\/\//i.test(imagePath)) return null;
  const clean = imagePath.split(/[?#]/, 1)[0];
  if (!/\.svg$/i.test(clean)) return null;
  return clean.replace(/^\/+/, '');
};

/**
 * Rasterizes an SVG string to a PNG buffer sized for social cards (1200px wide)
 * using the workspace's vendored Open Sans and DejaVu Sans Mono fonts.
 */
export const rasterizeSvgToPng = async (
  svgText,
  width = SOCIAL_IMAGE_WIDTH,
) => {
  const [, fontBuffers] = await Promise.all([ensureWasm(), loadFontBuffers()]);
  // `@resvg/resvg-wasm` ignores `monospaceFamily`/`sansSerifFamily` when custom
  // `fontBuffers` are supplied and falls back to `defaultFontFamily`, so map
  // generic CSS families explicitly on the copy passed to Resvg.
  const preparedSvg = svgText.replace(
    /font-family=(["'])([^"']+)\1/g,
    (_match, quote, families) => {
      const mapped = families
        .replace(/(?<![-\w])monospace(?![-\w])/g, 'DejaVu Sans Mono, monospace')
        .replace(/(?<![-\w])sans-serif(?![-\w])/g, 'Open Sans, sans-serif');
      return `font-family=${quote}${mapped}${quote}`;
    },
  );
  const resvg = new Resvg(preparedSvg, {
    fitTo: {mode: 'width', value: width},
    font: {
      fontBuffers,
      defaultFontFamily: 'Open Sans',
      sansSerifFamily: 'Open Sans',
      monospaceFamily: 'DejaVu Sans Mono',
    },
  });
  const rendered = resvg.render();
  const png = Buffer.from(rendered.asPng());
  rendered.free();
  resvg.free();
  return png;
};

/**
 * Rasterizes each referenced local `.svg` social image from `publicDir` into a
 * sibling `.png` under `outputDir`.
 */
export const rasterizeSocialImages = async (
  svgRelPaths,
  publicDir = path.join(packageDir, 'src/public'),
  outputDir = path.join(packageDir, '_site'),
) => {
  const written = [];
  for (const relPath of svgRelPaths) {
    const cleanRel = relPath.replace(/^\/+/, '');
    const srcPath = path.join(publicDir, cleanRel);
    const outRel = cleanRel.replace(/\.svg$/i, '.png');
    const outPath = path.join(outputDir, outRel);
    const svgText = await fs.readFile(srcPath, 'utf8');
    const png = await rasterizeSvgToPng(svgText);
    await fs.mkdir(path.dirname(outPath), {recursive: true});
    await fs.writeFile(outPath, png);
    written.push(outPath);
  }
  return written;
};
