import {test, describe} from 'node:test';
import assert from 'node:assert/strict';
import {existsSync, readFileSync, readdirSync} from 'node:fs';
import {dirname, join, relative, resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {
  createCompiler,
  createVirtualDirReader,
  createVirtualFileReader,
} from '@zena-lang/compiler';
import {DEFAULT_ZENAFX_WIT} from '../lib/zena-project.js';
import STDLIB_FILES from '../src/stdlib-data.json' with {type: 'json'};

const __dirname = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(__dirname, '../../..');

function collectFiles(
  srcDir: string,
  guestPrefix: string,
  out: Record<string, string>,
) {
  for (const entry of readdirSync(srcDir, {withFileTypes: true})) {
    const full = join(srcDir, entry.name);
    if (entry.isDirectory()) {
      collectFiles(full, `${guestPrefix}/${entry.name}`, out);
    } else if (
      entry.name.endsWith('.zena') ||
      entry.name.endsWith('.json') ||
      entry.name.endsWith('.wit')
    ) {
      out[`${guestPrefix}/${entry.name}`] = readFileSync(full, 'utf8');
    }
  }
}

describe('ZenaFX playground compilation', () => {
  test('playground bundle keeps zero static imports of zenafx-web', () => {
    const libDir = resolve(__dirname, '../lib');
    const files = readdirSync(libDir, {withFileTypes: true});
    for (const entry of files) {
      if (!entry.isFile() || !entry.name.endsWith('.js')) continue;
      const text = readFileSync(join(libDir, entry.name), 'utf8');
      assert.equal(
        text.includes('zenafx-web'),
        false,
        `${entry.name} should not statically import zenafx-web`,
      );
    }
  });

  test('compiles a ZenaFX app from virtual stdlib + zenafx-ui files using DEFAULT_ZENAFX_WIT', async () => {
    const virtualFiles: Record<string, string> = {
      ...(STDLIB_FILES as Record<string, string>),
      '/workspace/zena-package.json': JSON.stringify({
        dependencies: {
          zenafx: {wit: './packages/zenafx/wit'},
          'zenafx-ui': {path: './packages/zenafx-ui'},
        },
      }),
      '/workspace/packages/zenafx-ui/zena-package.json': readFileSync(
        resolve(repoRoot, 'packages/zenafx-ui/zena-package.json'),
        'utf8',
      ),
    };
    collectFiles(
      resolve(repoRoot, 'packages/zenafx-ui/src'),
      '/workspace/packages/zenafx-ui/src',
      virtualFiles,
    );
    collectFiles(
      resolve(repoRoot, 'packages/zenafx/wit'),
      '/workspace/packages/zenafx/wit',
      virtualFiles,
    );

    const compiler = await createCompiler({
      target: 'component',
      workspaceRoot: '/workspace',
      stdlibUrl: null,
      readFile: createVirtualFileReader(virtualFiles),
      listDir: createVirtualDirReader(virtualFiles),
    });

    const source = `
import {
  ui, View, Box, Text, TemplateInstance, Style, Justify, Align, rgb, full, runApp,
} from 'zenafx-ui';

let pageStyle = Style {
  width: full,
  height: full,
  background: rgb(0.12, 0.24, 0.52),
  justify: Justify.Center,
  align: Align.Center
};

let textStyle = Style { fontSize: 24.0, color: rgb(1.0, 1.0, 1.0) };

class App extends View {
  build(): TemplateInstance {
    return @ui Box {
      style: pageStyle,
      Text('Hello Playground!') { style: textStyle }
    };
  }
}

export function main(): void {
  console.log('zenafx-playground-mounted');
  runApp(new App());
}
`;

    const diagnostics = await compiler.check('main.zena', source);
    assert.deepStrictEqual(
      diagnostics.filter((d) => d.severity === 'error'),
      [],
      `Expected no errors, got ${JSON.stringify(diagnostics)}`,
    );

    const componentBytes = await compiler.compileToComponent(
      'main.zena',
      source,
      {
        target: 'component',
        witSource: DEFAULT_ZENAFX_WIT,
        worldName: 'app',
      },
    );
    assert.ok(componentBytes, 'expected compiled ZenaFX component bytes');
    assert.deepStrictEqual(
      [...componentBytes.slice(0, 8)],
      [0x00, 0x61, 0x73, 0x6d, 0x0d, 0x00, 0x01, 0x00],
    );

    // If the ZenaFX web engine + platform.wasm are already built, verify the
    // component boots, renders non-blank pixels, and emits stdout.
    const enginePath = resolve(
      repoRoot,
      'packages/zenafx-web/out/zenafx_web_engine.wasm',
    );
    const platformPath = resolve(repoRoot, 'packages/zenafx/out/platform.wasm');
    const fontPath = resolve(
      repoRoot,
      'packages/zenafx-web/fonts/DejaVuSansMono.ttf',
    );
    if (
      existsSync(enginePath) &&
      existsSync(platformPath) &&
      existsSync(fontPath)
    ) {
      const runtimeUrl = new URL(
        relative(
          __dirname,
          resolve(repoRoot, 'packages/zenafx-web/src/index.js'),
        ),
        import.meta.url,
      ).href;
      const runtime = (await import(runtimeUrl)) as {
        RenderEngineModule: {
          compile(a: Uint8Array, b: Uint8Array): Promise<any>;
        };
        ZenaFxComponentRunner: new (engine: any, opts: any) => any;
      };
      const mod = await runtime.RenderEngineModule.compile(
        readFileSync(enginePath),
        readFileSync(platformPath),
      );
      const engine = await mod.instantiate();
      const font = readFileSync(fontPath);
      engine.registerFont(font);
      engine.registerMonospaceFont(font);

      const stdoutChunks: string[] = [];
      const runner = new runtime.ZenaFxComponentRunner(engine, {
        onStdout: (bytes: Uint8Array) => {
          stdoutChunks.push(new TextDecoder().decode(bytes));
        },
      });
      await runner.load(componentBytes);
      runner.frame(320, 200);
      const pixels: Uint8Array = engine.rgbaPixels();
      let hasBlueBackground = false;
      for (let i = 0; i < pixels.length; i += 4) {
        if (pixels[i + 2] > 100 && pixels[i] < 60) {
          hasBlueBackground = true;
          break;
        }
      }
      assert.ok(hasBlueBackground, 'expected rendered ZenaFX scene pixels');
      assert.ok(
        stdoutChunks.join('').includes('zenafx-playground-mounted'),
        `expected stdout log, got ${JSON.stringify(stdoutChunks)}`,
      );
      runner.dispose();
      engine.dispose();
    }
  });
});
