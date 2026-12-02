import {
  DynamicFsBackend,
  FileSystemAccessBackend,
  MemoryFileSystem,
  RenderEngineModule,
  ZenaFxCanvasSurface,
  encodeLazyWasmStub,
  normalizeAbsPath,
} from '../../../zenafx-web/src/index.js';

let canvas = /** @type {HTMLCanvasElement} */ (
  document.getElementById('shell-canvas')
);
const viewportFrame = document.getElementById('shell-viewport-frame');
const statusEl = document.getElementById('shell-status');
const toastEl = document.getElementById('shell-toast');
const quickButtons = document.getElementById('shell-quick-buttons');
const resetBtn = document.getElementById('shell-reset-btn');
const uploadInput = /** @type {HTMLInputElement} */ (
  document.getElementById('shell-upload-input')
);
const drawerUploadInput = /** @type {HTMLInputElement} */ (
  document.getElementById('shell-drawer-upload-input')
);
const mountBtn = document.getElementById('shell-mount-btn');
const drawerMountBtn = document.getElementById('shell-drawer-mount-btn');
const unmountBtn = document.getElementById('shell-unmount-btn');
const cdLocalBtn = document.getElementById('shell-cd-local-btn');
const folderFallbackInput = /** @type {HTMLInputElement} */ (
  document.getElementById('shell-folder-fallback-input')
);
const filesToggleBtn = document.getElementById('shell-files-toggle');
const filesCountEl = document.getElementById('shell-files-count');
const filesDrawer = document.getElementById('shell-files-drawer');
const fileListEl = document.getElementById('shell-file-list');
const localMetaEl = document.getElementById('shell-local-meta');
const backendSelect = /** @type {HTMLSelectElement} */ (
  document.getElementById('shell-backend-select')
);

const statEls = {
  local: document.getElementById('shell-stat-local'),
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

const supportsDirectoryPicker =
  typeof window !== 'undefined' &&
  typeof (/** @type {any} */ (window).showDirectoryPicker) === 'function';

const formatBytes = (bytes) => {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
};

const setStatus = (msg) => {
  if (!msg) {
    statusEl.classList.add('hidden');
  } else {
    statusEl.textContent = msg;
    statusEl.classList.remove('hidden');
  }
};

let toastTimer = 0;
const showToast = (msg) => {
  toastEl.textContent = msg;
  toastEl.classList.add('visible');
  clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => {
    toastEl.classList.remove('visible');
  }, 3000);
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
 * Fetch a binary asset as `Uint8Array`, invoking `onDone` when complete.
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

/** Live host-backed `/work` workspace (enables upload & download). */
let workFs = new MemoryFileSystem();
workFs.mkdirpSync('/work');
/** @type {(() => void) | null} */
let workUnsub = null;

/** Live hot-swappable `/local` mount (File System Access API or folder copy). */
const localMount = new DynamicFsBackend('/local');
let localMountKind = 'none'; // 'none' | 'live' | 'copy'

let surface = null;
let engine = null;
let runner = null;
let mountSeq = 0;
let terminalFocused = false;

const downloadBytes = (filename, bytes) => {
  const blob = new Blob([bytes], {type: 'application/octet-stream'});
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
};

let renderFilesQueued = false;
const scheduleRenderFiles = () => {
  if (renderFilesQueued) return;
  renderFilesQueued = true;
  queueMicrotask(() => {
    renderFilesQueued = false;
    renderWorkFiles();
  });
};

const renderWorkFiles = () => {
  const entries = workFs
    .listFileEntries()
    .filter((e) => e.path.startsWith('/work/'));
  filesCountEl.textContent = String(entries.length);
  fileListEl.textContent = '';

  if (entries.length === 0) {
    const empty = document.createElement('li');
    empty.className = 'shell-local-meta';
    empty.textContent = 'No files in /work yet.';
    fileListEl.append(empty);
    return;
  }

  for (const entry of entries) {
    const rel = entry.path.slice('/work/'.length);
    const li = document.createElement('li');
    li.className = 'shell-file-row';

    const nameEl = document.createElement('span');
    nameEl.className = 'shell-file-name';
    nameEl.textContent = rel;
    nameEl.title = entry.path;

    const sizeEl = document.createElement('span');
    sizeEl.className = 'shell-file-size';
    sizeEl.textContent = formatBytes(entry.size);

    const dlBtn = document.createElement('button');
    dlBtn.type = 'button';
    dlBtn.textContent = '↓';
    dlBtn.title = `Download ${rel}`;
    dlBtn.addEventListener('click', () => {
      const bytes = workFs.readFileSync(entry.path);
      if (bytes !== null) {
        const base = rel.includes('/')
          ? rel.slice(rel.lastIndexOf('/') + 1)
          : rel;
        downloadBytes(base, bytes);
        showToast(`Downloaded ${rel}`);
      }
    });

    li.append(nameEl, sizeEl, dlBtn);
    fileListEl.append(li);
  }
};

const makeCode = (text) => {
  const el = document.createElement('code');
  el.textContent = text;
  return el;
};

const renderLocalMountStatus = () => {
  localMetaEl.textContent = '';
  if (!localMount.isMounted) {
    statEls.local.textContent = 'not mounted';
    mountBtn.textContent = supportsDirectoryPicker
      ? 'Mount Folder…'
      : 'Import Folder…';
    drawerMountBtn.textContent = supportsDirectoryPicker
      ? 'Mount Folder…'
      : 'Import Folder…';
    mountBtn.classList.remove('active');
    unmountBtn.hidden = true;
    cdLocalBtn.hidden = true;
    if (supportsDirectoryPicker) {
      localMetaEl.append(
        'Mount a folder from your computer to read and write files live at ',
        makeCode('/local'),
        '.',
      );
    } else {
      localMetaEl.append(
        'Import a folder from your computer into ',
        makeCode('/local'),
        ' (live disk sync requires a Chromium browser with the File System Access API).',
      );
    }
    return;
  }

  const label = localMount.label ?? 'folder';
  const modeTag = localMountKind === 'live' ? 'live disk' : 'imported copy';
  statEls.local.textContent = `${label} (${modeTag})`;
  mountBtn.textContent = `/local: ${label}`;
  drawerMountBtn.textContent = 'Switch Folder…';
  mountBtn.classList.add('active');
  unmountBtn.hidden = false;
  cdLocalBtn.hidden = false;
  if (localMountKind === 'live') {
    localMetaEl.append(
      makeCode('/local'),
      ' is linked live to ',
      makeCode(label),
      ' on your computer. Edits sync directly to disk.',
    );
  } else {
    localMetaEl.append(
      makeCode('/local'),
      ' holds an in-memory copy of ',
      makeCode(label),
      '.',
    );
  }
};

const uploadFileListToWork = async (fileList) => {
  const files = Array.from(fileList ?? []);
  if (files.length === 0) return;
  let count = 0;
  let lastPath = '';
  for (const file of files) {
    const rel = (file.webkitRelativePath || file.name).replace(/^\/+/, '');
    if (!rel) continue;
    const dest = normalizeAbsPath(`/work/${rel}`);
    const bytes = new Uint8Array(await file.arrayBuffer());
    workFs.writeFileSync(dest, bytes);
    count += 1;
    lastPath = dest;
  }
  if (count === 1) {
    showToast(`Uploaded ${lastPath}`);
  } else if (count > 1) {
    showToast(`Uploaded ${count} files to /work`);
  }
};

const importFolderIntoLocal = async (fileList) => {
  const files = Array.from(fileList ?? []);
  if (files.length === 0) return;
  const localFs = new MemoryFileSystem();
  localFs.mkdirpSync('/local');
  let rootName = 'folder';
  for (const file of files) {
    const rel = (file.webkitRelativePath || file.name).replace(/^\/+/, '');
    const slash = rel.indexOf('/');
    let inner = rel;
    if (slash > 0) {
      rootName = rel.slice(0, slash);
      inner = rel.slice(slash + 1);
    }
    if (!inner) continue;
    const bytes = new Uint8Array(await file.arrayBuffer());
    localFs.writeFileSync(`/local/${inner}`, bytes);
  }
  localMountKind = 'copy';
  localMount.mount(localFs, rootName);
  renderLocalMountStatus();
  showToast(`Imported ${rootName} → /local (${files.length} files)`);
};

const pickLocalFolder = async () => {
  if (!supportsDirectoryPicker) {
    folderFallbackInput.value = '';
    folderFallbackInput.click();
    return;
  }
  try {
    const dirHandle = await /** @type {any} */ (window).showDirectoryPicker({
      mode: 'readwrite',
    });
    const backend = new FileSystemAccessBackend(dirHandle, {
      mountRoot: '/local',
    });
    localMountKind = 'live';
    localMount.mount(backend, dirHandle.name);
    renderLocalMountStatus();
    showToast(`Mounted ${dirHandle.name} → /local (live)`);
  } catch (err) {
    if (err && err.name === 'AbortError') return;
    console.error(err);
    showToast(
      `Mount failed: ${err instanceof Error ? err.message : String(err)}`,
    );
  }
};

const readDroppedEntry = async (entry, prefix) => {
  if (entry.isFile) {
    const file = await new Promise((resolve, reject) =>
      entry.file(resolve, reject),
    );
    const bytes = new Uint8Array(await file.arrayBuffer());
    const dest = normalizeAbsPath(`${prefix}/${entry.name}`);
    workFs.writeFileSync(dest, bytes);
    return 1;
  }
  if (entry.isDirectory) {
    const dirReader = entry.createReader();
    const subEntries = [];
    while (true) {
      const batch = await new Promise((resolve, reject) =>
        dirReader.readEntries(resolve, reject),
      );
      if (!batch || batch.length === 0) break;
      subEntries.push(...batch);
    }
    let count = 0;
    for (const sub of subEntries) {
      count += await readDroppedEntry(sub, `${prefix}/${entry.name}`);
    }
    return count;
  }
  return 0;
};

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

const resetWorkFs = () => {
  workUnsub?.();
  workFs = new MemoryFileSystem();
  workFs.mkdirpSync('/work');
  workUnsub = workFs.onChange(scheduleRenderFiles);
  scheduleRenderFiles();
};

const mountShell = async ({resetWorkspace = false} = {}) => {
  const seq = ++mountSeq;
  setStatus('Starting ZenaFX Shell…');
  terminalFocused = false;
  surface?.dispose();
  surface = null;
  engine?.dispose();
  engine = null;
  runner = null;

  if (resetWorkspace) {
    resetWorkFs();
  }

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
    {
      guestPath: '/work',
      rootPath: '/work',
      backend: workFs,
      readOnly: false,
    },
    {
      guestPath: '/local',
      rootPath: '/local',
      backend: localMount,
      readOnly: false,
    },
  ];

  const lazyBinCache = new Map();
  const loadLazyBin = (name) => {
    let promise = lazyBinCache.get(name);
    if (!promise) {
      promise = fetchBytes(`${SHELL_BASE}/bin/${name}.wasm`);
      promise.catch(() => lazyBinCache.delete(name));
      lazyBinCache.set(name, promise);
    }
    return promise;
  };

  const nextRunner = await surface.loadComponent(shellBytes, {
    allowWasm: true,
    mounts,
    useWorker: true,
    lazyBinaryLoader: loadLazyBin,
  });
  if (seq !== mountSeq) return;
  runner = nextRunner;
  setStatus(null);

  // Give `shell.wasm` a beat to finish async VFS seeding and focus the terminal.
  setTimeout(() => {
    if (seq === mountSeq) {
      focusTerminal();
      scheduleRenderFiles();
    }
  }, 150);
};

const boot = async () => {
  if (!navigator.gpu) {
    const opt = backendSelect.querySelector('option[value="webgpu"]');
    if (opt) opt.textContent = 'WebGPU (unavailable)';
  }
  resetWorkFs();
  renderLocalMountStatus();

  const totalAssets = 5;
  let loaded = 0;
  const tick = () => {
    loaded += 1;
    setStatus(`Loading ZenaFX Shell (${loaded}/${totalAssets})…`);
  };
  setStatus(`Loading ZenaFX Shell (0/${totalAssets})…`);

  const [engineBuf, platformBuf, fontData, monoFontData, shellData] =
    await Promise.all([
      fetchBytes(`${ZENAFX_BASE}/zenafx_web_engine.wasm`, tick),
      fetchBytes(`${ZENAFX_BASE}/platform.wasm`, tick),
      fetchBytes(`${ZENAFX_BASE}/font.ttf`, tick),
      fetchBytes(`${ZENAFX_BASE}/font-mono.ttf`, tick),
      fetchBytes(`${SHELL_BASE}/shell.wasm`, tick),
    ]);

  setStatus('Compiling ZenaFX render engine…');
  engineModule = await RenderEngineModule.compile(engineBuf, platformBuf);
  fontBytes = fontData;
  monoFontBytes = monoFontData;
  shellBytes = shellData;

  hostBinFs = new MemoryFileSystem();
  for (const filename of HOST_BINS) {
    const toolName = filename.replace(/\.wasm$/, '');
    hostBinFs.writeFileSync(
      `/host-bin/${filename}`,
      encodeLazyWasmStub(toolName),
    );
  }
  hostCliFs = new MemoryFileSystem({
    '/host-cli/zena.wasm': encodeLazyWasmStub('zena'),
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

uploadInput.addEventListener('change', () => {
  uploadFileListToWork(uploadInput.files)
    .then(() => {
      uploadInput.value = '';
    })
    .catch((err) => showToast(`Upload failed: ${err.message}`));
});

drawerUploadInput.addEventListener('change', () => {
  uploadFileListToWork(drawerUploadInput.files)
    .then(() => {
      drawerUploadInput.value = '';
    })
    .catch((err) => showToast(`Upload failed: ${err.message}`));
});

folderFallbackInput.addEventListener('change', () => {
  importFolderIntoLocal(folderFallbackInput.files)
    .then(() => {
      folderFallbackInput.value = '';
    })
    .catch((err) => showToast(`Import failed: ${err.message}`));
});

mountBtn.addEventListener('click', () => {
  pickLocalFolder();
});

drawerMountBtn.addEventListener('click', () => {
  pickLocalFolder();
});

unmountBtn.addEventListener('click', () => {
  localMount.unmount();
  localMountKind = 'none';
  renderLocalMountStatus();
  showToast('Unmounted /local');
});

cdLocalBtn.addEventListener('click', () => {
  runQuickCommand('cd /local && ls').catch((err) => console.error(err));
});

filesToggleBtn.addEventListener('click', () => {
  const hidden = filesDrawer.classList.toggle('hidden');
  filesToggleBtn.classList.toggle('active', !hidden);
  if (!hidden) {
    renderWorkFiles();
  }
});

// Drag-and-drop files or folders directly onto the terminal viewport.
let dragDepth = 0;
viewportFrame.addEventListener('dragenter', (e) => {
  e.preventDefault();
  dragDepth += 1;
  viewportFrame.classList.add('drag-over');
});
viewportFrame.addEventListener('dragover', (e) => {
  e.preventDefault();
  if (e.dataTransfer) e.dataTransfer.dropEffect = 'copy';
});
viewportFrame.addEventListener('dragleave', () => {
  dragDepth = Math.max(0, dragDepth - 1);
  if (dragDepth === 0) {
    viewportFrame.classList.remove('drag-over');
  }
});
viewportFrame.addEventListener('drop', async (e) => {
  e.preventDefault();
  dragDepth = 0;
  viewportFrame.classList.remove('drag-over');
  const dt = e.dataTransfer;
  if (!dt) return;
  try {
    if (
      dt.items &&
      dt.items.length > 0 &&
      typeof dt.items[0].webkitGetAsEntry === 'function'
    ) {
      let count = 0;
      for (const item of Array.from(dt.items)) {
        const entry = item.webkitGetAsEntry();
        if (entry) {
          count += await readDroppedEntry(entry, '/work');
        }
      }
      if (count > 0) {
        showToast(
          count === 1
            ? 'Uploaded 1 file to /work'
            : `Uploaded ${count} files to /work`,
        );
      }
    } else if (dt.files && dt.files.length > 0) {
      await uploadFileListToWork(dt.files);
    }
  } catch (err) {
    showToast(
      `Drop failed: ${err instanceof Error ? err.message : String(err)}`,
    );
  }
});

resetBtn.addEventListener('click', () => {
  if (!engineModule) return;
  mountShell({resetWorkspace: true}).catch((err) =>
    setStatus(`Error: ${err.message}`),
  );
});

backendSelect.addEventListener('change', () => {
  if (!engineModule) return;
  mountShell().catch((err) => setStatus(`Error: ${err.message}`));
});

boot().catch((err) => {
  console.error(err);
  setStatus(`Failed to start: ${err.message}`);
});
