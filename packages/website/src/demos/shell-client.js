import {
  MemoryFileSystem,
  RenderEngineModule,
  ZenaFxCanvasSurface,
  normalizeAbsPath,
} from '../../../zenafx-web/src/index.js';

let canvas = /** @type {HTMLCanvasElement} */ (
  document.getElementById('shell-canvas')
);
const statusEl = document.getElementById('shell-status');
const quickButtons = document.getElementById('shell-quick-buttons');
const resetBtn = document.getElementById('shell-reset-btn');
const backendSelect = /** @type {HTMLSelectElement} */ (
  document.getElementById('shell-backend-select')
);

const statEls = {
  frames: document.getElementById('shell-stat-frames'),
  solves: document.getElementById('shell-stat-solves'),
  ms: document.getElementById('shell-stat-ms'),
  backend: document.getElementById('shell-stat-backend'),
  stdlib: document.getElementById('shell-stat-stdlib'),
};

const ZENAFX_BASE = '/demos/zenafx';
const SHELL_BASE = '/demos/shell';

const HOST_BINS = [
  'prompts.wasm',
  'changes.wasm',
  'zenadoc.wasm',
  'zebra.wasm',
];

const setStatus = (msg) => {
  if (!msg) {
    statusEl.classList.add('hidden');
  } else {
    statusEl.textContent = msg;
    statusEl.classList.remove('hidden');
  }
};

/**
 * Replace the `<canvas>` DOM node with a fresh element so switching between
 * `'canvas2d'` and `'webgpu'` is not blocked by HTML Canvas context locking.
 */
const replaceCanvas = () => {
  const fresh = document.createElement('canvas');
  fresh.id = 'shell-canvas';
  canvas.replaceWith(fresh);
  canvas = fresh;
  return fresh;
};

/**
 * Fetch a binary asset as `Uint8Array`, invoking `onProgress` when complete.
 * @param {string} url
 * @param {() => void} onDone
 */
const fetchBytes = async (url, onDone) => {
  const res = await fetch(url);
  if (!res.ok) {
    throw new Error(`Failed to fetch ${url} (${res.status})`);
  }
  const buf = await res.arrayBuffer();
  onDone();
  return new Uint8Array(buf);
};

/**
 * Lazy on-demand read-only `FsBackend` for `/stdlib`: answers `stat('/stdlib')`
 * immediately so `shell.wasm` detects `/stdlib` at boot without blocking initial
 * render, and fetches `/demos/shell/stdlib.json` once on first actual access
 * by `zena` or `zenadoc`.
 */
const createLazyStdlibBackend = () => {
  /** @type {Promise<MemoryFileSystem> | null} */
  let loadPromise = null;

  const ensureLoaded = () => {
    if (loadPromise !== null) return loadPromise;
    statEls.stdlib.textContent = 'loading…';
    loadPromise = (async () => {
      const res = await fetch(`${SHELL_BASE}/stdlib.json`);
      if (!res.ok) {
        statEls.stdlib.textContent = 'error';
        throw new Error(`Failed to fetch stdlib.json (${res.status})`);
      }
      const manifest = await res.json();
      const mfs = new MemoryFileSystem(manifest);
      const count = Object.keys(manifest).length;
      statEls.stdlib.textContent = `${count} files`;
      return mfs;
    })();
    return loadPromise;
  };

  return {
    async stat(path) {
      if (normalizeAbsPath(path) === '/stdlib') {
        return {type: 'directory', size: 0, mtimeMs: 0};
      }
      const mfs = await ensureLoaded();
      return mfs.stat(path);
    },
    async readDir(path) {
      const mfs = await ensureLoaded();
      return mfs.readDir(path);
    },
    async readFile(path) {
      const mfs = await ensureLoaded();
      return mfs.readFile(path);
    },
  };
};

let engineModule = null;
let fontBytes = null;
let monoFontBytes = null;
let shellBytes = null;
/** @type {MemoryFileSystem | null} */
let hostBinFs = null;
/** @type {MemoryFileSystem | null} */
let hostCliFs = null;
const stdlibBackend = createLazyStdlibBackend();

let surface = null;
let engine = null;
let runner = null;
let mountSeq = 0;
let terminalFocused = false;

const focusTerminal = () => {
  if (!surface || !runner) return;
  canvas.focus({preventScroll: true});
  if (!terminalFocused) {
    const rect = canvas.getBoundingClientRect();
    const x = Math.max(10, rect.width * 0.5);
    const y = Math.max(10, rect.height * 0.5);
    runner.pointer({type: 'button', x, y, button: 0, down: true});
    runner.pointer({type: 'button', x, y, button: 0, down: false});
    terminalFocused = true;
  }
};

const runQuickCommand = async (cmd) => {
  if (!runner) return;
  focusTerminal();
  await runner.waitForDeliveries();
  runner.pasteText(cmd);
  await runner.waitForDeliveries();
  runner.key({
    down: true,
    key: 'Enter',
    code: 'Enter',
    modifiers: {shift: false, control: false, alt: false, meta: false},
    repeat: false,
    text: null,
  });
  await runner.waitForDeliveries();
  surface?.requestRedraw();
};

const mountShell = async () => {
  const seq = ++mountSeq;
  setStatus('Starting ZenaFX Shell…');
  terminalFocused = false;
  surface?.dispose();
  surface = null;
  engine?.dispose();
  engine = null;
  runner = null;

  const targetCanvas = replaceCanvas();
  const nextEngine = await engineModule.instantiate();
  if (seq !== mountSeq) {
    nextEngine.dispose();
    return;
  }
  nextEngine.registerFont(fontBytes);
  nextEngine.registerMonospaceFont(monoFontBytes);

  const nextSurface = await ZenaFxCanvasSurface.create(
    targetCanvas,
    nextEngine,
    {
      backend: /** @type {'canvas2d' | 'webgpu'} */ (backendSelect.value),
      background: {r: 0.055, g: 0.063, b: 0.09, a: 1},
      onFrame: (stats) => {
        statEls.frames.textContent = String(stats.frames);
        statEls.solves.textContent = String(stats.solves);
        statEls.ms.textContent = `${stats.frameTimeMs.toFixed(1)} ms`;
        statEls.backend.textContent = stats.backend;
      },
    },
  );
  if (seq !== mountSeq) {
    nextSurface.dispose();
    nextEngine.dispose();
    return;
  }

  engine = nextEngine;
  surface = nextSurface;
  backendSelect.value = surface.backend;
  statEls.backend.textContent = surface.backend;

  const mounts = [
    {
      guestPath: '/host-bin',
      rootPath: '/host-bin',
      backend: hostBinFs,
      readOnly: true,
    },
    {
      guestPath: '/host-cli',
      rootPath: '/host-cli',
      backend: hostCliFs,
      readOnly: true,
    },
    {
      guestPath: '/stdlib',
      rootPath: '/stdlib',
      backend: stdlibBackend,
      readOnly: true,
    },
  ];

  const nextRunner = await surface.loadComponent(shellBytes, {
    allowWasm: true,
    mounts,
    useWorker: true,
  });
  if (seq !== mountSeq) return;
  runner = nextRunner;
  setStatus(null);

  // Give `shell.wasm` a beat to finish async VFS seeding and focus the terminal.
  setTimeout(() => {
    if (seq === mountSeq) {
      focusTerminal();
    }
  }, 150);
};

const boot = async () => {
  if (!navigator.gpu) {
    const opt = backendSelect.querySelector('option[value="webgpu"]');
    if (opt) opt.textContent = 'WebGPU (unavailable)';
  }

  const totalAssets = 5 + HOST_BINS.length + 1;
  let loaded = 0;
  const tick = () => {
    loaded += 1;
    setStatus(`Loading ZenaFX Shell & Wasm CLIs (${loaded}/${totalAssets})…`);
  };
  setStatus(`Loading ZenaFX Shell & Wasm CLIs (0/${totalAssets})…`);

  const [
    engineBuf,
    platformBuf,
    fontData,
    monoFontData,
    shellData,
    zenaCliData,
    ...hostBinData
  ] = await Promise.all([
    fetchBytes(`${ZENAFX_BASE}/zenafx_web_engine.wasm`, tick),
    fetchBytes(`${ZENAFX_BASE}/platform.wasm`, tick),
    fetchBytes(`${ZENAFX_BASE}/font.ttf`, tick),
    fetchBytes(`${ZENAFX_BASE}/font-mono.ttf`, tick),
    fetchBytes(`${SHELL_BASE}/shell.wasm`, tick),
    fetchBytes(`${SHELL_BASE}/bin/zena.wasm`, tick),
    ...HOST_BINS.map((name) => fetchBytes(`${SHELL_BASE}/bin/${name}`, tick)),
  ]);

  setStatus('Compiling ZenaFX render engine…');
  engineModule = await RenderEngineModule.compile(engineBuf, platformBuf);
  fontBytes = fontData;
  monoFontBytes = monoFontData;
  shellBytes = shellData;

  hostBinFs = new MemoryFileSystem();
  for (let i = 0; i < HOST_BINS.length; i++) {
    hostBinFs.writeFileSync(`/host-bin/${HOST_BINS[i]}`, hostBinData[i]);
  }
  hostCliFs = new MemoryFileSystem({
    '/host-cli/zena.wasm': zenaCliData,
  });

  statEls.stdlib.textContent = 'on demand';
  await mountShell();
};

quickButtons.addEventListener('click', (e) => {
  const btn = /** @type {HTMLElement} */ (e.target).closest('button[data-cmd]');
  if (!btn) return;
  const cmd = btn.dataset.cmd;
  if (cmd) {
    runQuickCommand(cmd).catch((err) => console.error(err));
  }
});

resetBtn.addEventListener('click', () => {
  if (!engineModule) return;
  mountShell().catch((err) => setStatus(`Error: ${err.message}`));
});

backendSelect.addEventListener('change', () => {
  if (!engineModule) return;
  mountShell().catch((err) => setStatus(`Error: ${err.message}`));
});

boot().catch((err) => {
  console.error(err);
  setStatus(`Failed to start: ${err.message}`);
});
