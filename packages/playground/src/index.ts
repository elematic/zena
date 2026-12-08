/**
 * An embeddable Zena playground.
 *
 * Importing this module registers `<zena-playground>`, `<zena-project>`,
 * `<zena-file-editor>`, `<zena-console>`, and `<zena-tab-bar>`.
 */

export {ZenaProject, DEFAULT_ZENAFX_WIT} from './zena-project.js';
export {ZenaPlayground} from './zena-playground.js';
export {ZenaFileEditor} from './zena-file-editor.js';
export {ZenaConsole} from './zena-console.js';
export {ZenaOutput, OPT_LEVEL_OPTIONS} from './zena-output.js';
export {ZenaPreview, parsePreviewAddress} from './zena-preview.js';
export {ZenaFxPreview} from './zena-fx-preview.js';
export {
  ZenaTerminal,
  syncProjectFilesToWorkFs,
  collectWorkFsTextChanges,
} from './zena-terminal.js';
export {ZenaTabBar} from './zena-tab-bar.js';
export {ZenaCodeExportDialog} from './zena-code-export-dialog.js';
export {ZenaThemeSelector, THEME_OPTIONS} from './zena-theme-selector.js';
export {PlaygroundConnectedElement} from './connected-element.js';
export {unindent} from './util.js';
export {
  generateCodeSvg,
  exportCodeToPngBlob,
  copyCodeImageToClipboard,
  downloadCodeImage,
  THEMES,
  BACKGROUNDS,
  getAvailableThemes,
  getAvailableBackgrounds,
  type ExportCodeImageOptions,
  type ThemeInfo,
  type BackgroundInfo,
} from './zena-code-export.js';

export {default as STDLIB_FILES} from './stdlib-data.json' with {type: 'json'};
export type {
  CompileStats,
  CompletionItem,
  ConsoleEntry,
  ConsoleLevel,
  Diagnostic,
  FormatRequest,
  FormatResponse,
  HoverInfo,
  OptLevel,
  PlaygroundStatus,
  ProjectManifest,
  SampleFile,
  WorkerRequest,
  WorkerResponse,
} from './types.js';
export type {
  HttpError,
  VirtualFile,
} from './preview-shared/service-worker-api.js';
