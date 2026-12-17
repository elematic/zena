import type {OptLevel, SampleFile, ZenaPlayground} from '@zena-lang/playground';
import '@radica/ui/components/icon-button/icon-button.js';
import '@radica/bootstrap-icons/icons/layout-sidebar.svg.js';
import {BehaviorElement} from './light-element.js';

let examplePlaygroundCount = 0;

interface ExampleItem {
  id: string;
  title: string;
  category?: string;
  description?: string;
  href?: string;
  linkLabel?: string;
  files: Record<string, string>;
  currentFiles: Record<string, string>;
  solutionFiles?: Record<string, string>;
  savedUserFiles?: Record<string, string>;
  showingSolution?: boolean;
  allowUnused?: boolean;
  preview?: boolean;
  component?: boolean;
  worldName?: string;
  optLevel?: OptLevel;
  server?: boolean;
  zenafx?: boolean;
  terminal?: boolean;
  hiddenFiles?: Set<string>;
  selectedFile?: string;
}

function unindent(text: string): string {
  const lines = text.split('\n');
  while (lines.length > 0 && lines[0].trim() === '') {
    lines.shift();
  }
  while (lines.length > 0 && lines[lines.length - 1].trim() === '') {
    lines.pop();
  }
  if (lines.length === 0) return '';

  let minIndent = Infinity;
  for (const line of lines) {
    if (line.trim().length > 0) {
      const match = line.match(/^[ \t]*/);
      const indent = match ? match[0].length : 0;
      if (indent < minIndent) minIndent = indent;
    }
  }

  if (minIndent !== Infinity && minIndent > 0) {
    return lines
      .map((line) => (line.length >= minIndent ? line.slice(minIndent) : line))
      .join('\n');
  }
  return lines.join('\n');
}

function slugify(text: string): string {
  return text
    .trim()
    .toLowerCase()
    .replace(/&/g, 'and')
    .replace(/[^\w\s-]/g, '')
    .replace(/\s+/g, '-')
    .replace(/-+/g, '-');
}

/**
 * An interactive example playground with desktop vertical sidebar navigation
 * and mobile dropdown selection (embedded mode), or a full-screen application
 * layout with a collapsible categorized drawer (fullpage mode).
 *
 * Authored in Markdown with child `<figure>` blocks, each containing a `<figcaption>`
 * and one or more code blocks or `<script type="sample/zena">` tags:
 *
 * ```html
 * <zena-example-playground fullpage>
 *   <figure id="example-functions" category="Basics">
 *     <figcaption>Functions</figcaption>
 *     ```zena
 *     export function main() { console.log('Hello'); }
 *     ```
 *   </figure>
 * </zena-example-playground>
 * ```
 */
export class ZenaExamplePlayground extends BehaviorElement {
  #upgraded = false;
  private examples: ExampleItem[] = [];
  private activeIndex = 0;

  connectedCallback(): void {
    if (this.#upgraded) return;

    const figures = [...this.querySelectorAll<HTMLElement>(':scope > figure')];
    if (figures.length === 0) return;
    this.#upgraded = true;

    const signal = this.disconnectedSignal;
    const id = `example-pg-${examplePlaygroundCount++}`;
    const isFullpage = this.hasAttribute('fullpage');
    const storageKey = this.getAttribute('storage-key') || undefined;
    const customSidebarTitle = this.getAttribute('sidebar-title') || 'Examples';

    const loadSavedFiles = (
      slug: string,
      defaults: Record<string, string>,
    ): Record<string, string> => {
      if (!storageKey) return {...defaults};
      try {
        const raw = window.localStorage.getItem(
          `zena-playground:${storageKey}:${slug}`,
        );
        if (!raw) return {...defaults};
        const parsed: unknown = JSON.parse(raw);
        if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
          const merged: Record<string, string> = {...defaults};
          for (const [k, v] of Object.entries(
            parsed as Record<string, unknown>,
          )) {
            if (typeof v === 'string') {
              merged[k] = v;
            }
          }
          return merged;
        }
      } catch {
        // Ignore storage errors (private mode, quota, invalid JSON).
      }
      return {...defaults};
    };

    const saveFiles = (slug: string, files: Record<string, string>) => {
      if (!storageKey) return;
      try {
        window.localStorage.setItem(
          `zena-playground:${storageKey}:${slug}`,
          JSON.stringify(files),
        );
      } catch {
        // Ignore storage errors.
      }
    };

    const clearSavedFiles = (slug: string) => {
      if (!storageKey) return;
      try {
        window.localStorage.removeItem(`zena-playground:${storageKey}:${slug}`);
      } catch {
        // Ignore storage errors.
      }
    };

    // Extract all example definitions
    this.examples = figures.map((figure, i) => {
      const caption = figure.querySelector('figcaption');
      const title = caption?.textContent?.trim() || `Example ${i + 1}`;
      const slug = figure.id || `example-${slugify(title)}`;
      const category = figure.getAttribute('category') || undefined;
      const href = figure.getAttribute('data-href') || undefined;
      const linkLabel =
        figure.getAttribute('data-link-label') || 'Open challenge';
      const descEl = figure.querySelector(':scope > p');
      const description = descEl?.textContent?.trim() || undefined;
      const allowUnused =
        figure.hasAttribute('allow-unused') ||
        figure.hasAttribute('allow-unused-variables') ||
        figure.hasAttribute('no-unused-warnings');
      const preview = figure.hasAttribute('preview');
      const component = figure.hasAttribute('component');
      const worldName = figure.getAttribute('world-name') || undefined;
      const rawOptLevel =
        figure.getAttribute('opt-level') ?? this.getAttribute('opt-level');
      const parsedOptLevel =
        rawOptLevel !== null ? Number(rawOptLevel) : undefined;
      const optLevel: OptLevel | undefined =
        parsedOptLevel === 0 || parsedOptLevel === 1 || parsedOptLevel === 2
          ? parsedOptLevel
          : undefined;
      const server = figure.hasAttribute('server');
      const zenafx = figure.hasAttribute('zenafx');
      const terminal = figure.hasAttribute('terminal');

      const sampleScripts = Array.from(
        figure.querySelectorAll<HTMLScriptElement>('script[type^="sample/"]'),
      );

      const files: Record<string, string> = {};
      const solutionFiles: Record<string, string> = {};
      const hiddenFiles = new Set<string>();
      let selectedFile: string | undefined;
      if (sampleScripts.length > 0) {
        for (let sIdx = 0; sIdx < sampleScripts.length; sIdx++) {
          const script = sampleScripts[sIdx];
          const filename =
            script.getAttribute('filename') ||
            (sIdx === 0 ? 'main.zena' : `file_${sIdx}.zena`);
          const rawText = (script.textContent ?? '')
            .replace(/<\\\/script>/gi, '</script>')
            .replace(/&lt;\\?\/script(?:>|&gt;)/gi, '</script>');
          const preserveWhitespace = script.hasAttribute('preserve-whitespace');
          const content = preserveWhitespace ? rawText : unindent(rawText);
          if (script.hasAttribute('data-solution')) {
            solutionFiles[filename] = content;
          } else {
            files[filename] = content;
            if (script.hasAttribute('hidden')) {
              hiddenFiles.add(filename);
            }
            if (script.hasAttribute('selected')) {
              selectedFile = filename;
            }
          }
        }
      } else {
        const codeEl =
          figure.querySelector('pre code') ?? figure.querySelector('code');
        if (!codeEl) {
          console.warn(
            `[zena-example-playground] Figure "${slug}" is missing a <pre><code> or <script> block.`,
          );
        }
        const rawCode = codeEl?.textContent ?? '';
        files['main.zena'] = unindent(rawCode);
      }

      // Hide static figures so only the upgraded playground is displayed.
      // Remove id from hidden figure to avoid duplicate element IDs.
      figure.removeAttribute('id');
      figure.setAttribute('hidden', '');
      figure.style.display = 'none';

      return {
        id: slug,
        title,
        category,
        description,
        href,
        linkLabel,
        files: {...files},
        currentFiles: loadSavedFiles(slug, files),
        solutionFiles:
          Object.keys(solutionFiles).length > 0 ? solutionFiles : undefined,
        allowUnused,
        preview,
        component,
        worldName,
        optLevel,
        server,
        zenafx,
        terminal,
        hiddenFiles: hiddenFiles.size > 0 ? hiddenFiles : undefined,
        selectedFile,
      };
    });

    const sandboxBaseUrl = this.getAttribute('sandbox-base-url');
    const zenafxBaseUrl = this.getAttribute('zenafx-base-url');
    const shellBaseUrl = this.getAttribute('shell-base-url');
    const wrapper = document.createElement('div');
    let tabs: HTMLButtonElement[] = [];
    let select: HTMLSelectElement | undefined;
    let playground: ZenaPlayground;
    let headerBar: HTMLElement | undefined;
    let headerTitle: HTMLElement | undefined;
    let headerDesc: HTMLElement | undefined;
    let headerLink: HTMLAnchorElement | undefined;
    let solutionBtn: HTMLButtonElement | undefined;
    let resetBtn: HTMLButtonElement | undefined;

    if (isFullpage) {
      wrapper.className = 'example-playground-wrapper is-fullpage';

      // Backdrop for mobile slide-over drawer
      const backdrop = document.createElement('div');
      backdrop.className = 'example-sidebar-backdrop';

      // Left drawer sidebar
      const sidebar = document.createElement('aside');
      sidebar.className = 'example-sidebar';
      sidebar.setAttribute('aria-label', 'Code examples');

      // Sidebar header
      const sidebarHeader = document.createElement('div');
      sidebarHeader.className = 'example-sidebar-header';

      const sidebarTitle = document.createElement('span');
      sidebarTitle.className = 'example-sidebar-title';
      sidebarTitle.textContent = customSidebarTitle;

      const closeBtn = document.createElement('button');
      closeBtn.type = 'button';
      closeBtn.className = 'example-sidebar-close';
      closeBtn.setAttribute('aria-label', 'Close examples');
      closeBtn.innerHTML = '&#x2715;';

      sidebarHeader.append(sidebarTitle, closeBtn);

      // Group examples by category
      const sidebarList = document.createElement('div');
      sidebarList.className = 'example-sidebar-list';
      sidebarList.setAttribute('role', 'tablist');
      sidebarList.setAttribute('aria-orientation', 'vertical');
      sidebarList.setAttribute('aria-label', 'Code examples');

      const categories: Array<{
        name: string;
        items: Array<{index: number; example: ExampleItem}>;
      }> = [];

      this.examples.forEach((ex, i) => {
        const catName = ex.category || 'Examples';
        let cat = categories.find((c) => c.name === catName);
        if (!cat) {
          cat = {name: catName, items: []};
          categories.push(cat);
        }
        cat.items.push({index: i, example: ex});
      });

      tabs = new Array(this.examples.length);

      categories.forEach((cat) => {
        const catHeading = document.createElement('div');
        catHeading.className = 'example-category-header';
        catHeading.textContent = cat.name;
        sidebarList.append(catHeading);

        cat.items.forEach(({index: i, example: ex}) => {
          const itemBtn = document.createElement('button');
          itemBtn.type = 'button';
          itemBtn.id = ex.id;
          itemBtn.className = 'example-sidebar-item';
          itemBtn.setAttribute('role', 'tab');
          itemBtn.setAttribute('aria-controls', `${id}-playground`);

          const bullet = document.createElement('span');
          bullet.className = 'example-item-bullet';
          bullet.setAttribute('aria-hidden', 'true');
          bullet.textContent = '◆';

          const label = document.createElement('span');
          label.className = 'example-item-label';
          label.textContent = ex.title;

          itemBtn.append(bullet, label);
          sidebarList.append(itemBtn);
          tabs[i] = itemBtn;
        });
      });

      sidebar.append(sidebarHeader, sidebarList);

      // Main playground container
      const playgroundPane = document.createElement('div');
      playgroundPane.className = 'example-playground-pane';

      // Reopen toggle button slotted into playground tab bar when sidebar is collapsed
      const toggleBtn = document.createElement('rad-icon-button');
      toggleBtn.setAttribute('slot', 'start');
      toggleBtn.className = 'example-sidebar-toggle';
      toggleBtn.setAttribute('icon-name', 'layout-sidebar');
      toggleBtn.setAttribute('size', 'small');
      toggleBtn.setAttribute('variant', 'text');
      toggleBtn.setAttribute('title', 'Open examples');
      toggleBtn.setAttribute('aria-label', 'Open examples');

      // Optional per-example header bar (shown when an example has a link,
      // description, or persistent storage).
      headerBar = document.createElement('div');
      headerBar.className = 'example-header-bar';
      headerBar.hidden = true;

      const headerInfo = document.createElement('div');
      headerInfo.className = 'example-header-info';

      headerTitle = document.createElement('span');
      headerTitle.className = 'example-header-title';

      headerDesc = document.createElement('span');
      headerDesc.className = 'example-header-description';

      headerInfo.append(headerTitle, headerDesc);

      const headerActions = document.createElement('div');
      headerActions.className = 'example-header-actions';

      headerLink = document.createElement('a');
      headerLink.className = 'example-header-link';
      headerLink.target = '_blank';
      headerLink.rel = 'noopener noreferrer';
      headerLink.hidden = true;

      solutionBtn = document.createElement('button');
      solutionBtn.type = 'button';
      solutionBtn.className = 'example-header-solution';
      solutionBtn.textContent = 'Show Solution';
      solutionBtn.title = 'Fill in the example solution (keeps input.txt)';
      solutionBtn.hidden = true;

      resetBtn = document.createElement('button');
      resetBtn.type = 'button';
      resetBtn.className = 'example-header-reset';
      resetBtn.textContent = 'Reset';
      resetBtn.title = 'Restore starter files for this puzzle';
      resetBtn.hidden = !storageKey;

      headerActions.append(headerLink, solutionBtn, resetBtn);
      headerBar.append(headerInfo, headerActions);

      playground = document.createElement('zena-playground') as ZenaPlayground;
      playground.id = `${id}-playground`;
      playground.setAttribute('tabs', 'always');
      playground.layout = 'horizontal';
      if (sandboxBaseUrl) {
        playground.sandboxBaseUrl = sandboxBaseUrl;
      }
      if (zenafxBaseUrl) {
        playground.zenafxBaseUrl = zenafxBaseUrl;
      }
      if (shellBaseUrl) {
        playground.shellBaseUrl = shellBaseUrl;
      }
      playground.append(toggleBtn);

      playgroundPane.append(headerBar, playground);
      wrapper.append(backdrop, sidebar, playgroundPane);

      const toggleSidebar = (open: boolean) => {
        if (open) {
          wrapper.classList.remove('sidebar-collapsed');
          wrapper.classList.add('sidebar-open');
        } else {
          wrapper.classList.add('sidebar-collapsed');
          wrapper.classList.remove('sidebar-open');
        }
      };

      closeBtn.addEventListener('click', () => toggleSidebar(false), {signal});
      toggleBtn.addEventListener('click', () => toggleSidebar(true), {signal});
      backdrop.addEventListener('click', () => toggleSidebar(false), {signal});

      // Item click handling
      sidebarList.addEventListener(
        'click',
        (e) => {
          const tab = (e.target as HTMLElement).closest('button');
          const index = tab ? tabs.indexOf(tab as HTMLButtonElement) : -1;
          if (index >= 0) {
            selectExample(index, true);
            if (window.innerWidth < 768) {
              toggleSidebar(false);
            }
          }
        },
        {signal},
      );

      // Keyboard navigation
      sidebarList.addEventListener(
        'keydown',
        (e: KeyboardEvent) => {
          const current = this.activeIndex;
          let nextIndex = -1;

          if (e.key === 'ArrowDown') {
            nextIndex = (current + 1) % tabs.length;
          } else if (e.key === 'ArrowUp') {
            nextIndex = (current - 1 + tabs.length) % tabs.length;
          } else if (e.key === 'Home') {
            nextIndex = 0;
          } else if (e.key === 'End') {
            nextIndex = tabs.length - 1;
          }

          if (nextIndex >= 0) {
            e.preventDefault();
            selectExample(nextIndex, true);
            tabs[nextIndex]?.focus();
          }
        },
        {signal},
      );
    } else {
      // Embedded mode (used on home page)
      wrapper.className = 'example-playground-wrapper';

      // Mobile / narrow dropdown selector
      const dropdownWrapper = document.createElement('div');
      dropdownWrapper.className = 'example-selector-dropdown';

      const selectLabel = document.createElement('label');
      selectLabel.className = 'example-select-label';
      selectLabel.htmlFor = `${id}-select`;
      selectLabel.textContent = 'Example:';

      const selectContainer = document.createElement('div');
      selectContainer.className = 'example-select-container';

      select = document.createElement('select');
      select.id = `${id}-select`;
      select.className = 'example-select';
      select.setAttribute('aria-label', 'Choose code example');

      this.examples.forEach((ex, i) => {
        const opt = document.createElement('option');
        opt.value = String(i);
        opt.textContent = ex.title;
        select?.append(opt);
      });

      const selectIcon = document.createElement('span');
      selectIcon.className = 'example-select-icon';
      selectIcon.setAttribute('aria-hidden', 'true');
      selectIcon.innerHTML = '&#x25BE;';

      selectContainer.append(select, selectIcon);
      dropdownWrapper.append(selectLabel, selectContainer);

      // Desktop tabs sidebar list
      const tabsList = document.createElement('div');
      tabsList.className = 'example-selector-tabs';
      tabsList.setAttribute('role', 'tablist');
      tabsList.setAttribute('aria-orientation', 'vertical');
      tabsList.setAttribute('aria-label', 'Code examples');

      tabs = this.examples.map((ex) => {
        const tab = document.createElement('button');
        tab.type = 'button';
        tab.id = ex.id;
        tab.className = 'example-tab-button';
        tab.setAttribute('role', 'tab');
        tab.textContent = ex.title;
        tab.setAttribute('aria-controls', `${id}-playground`);
        tabsList.append(tab);
        return tab;
      });

      // Playground container
      const playgroundPane = document.createElement('div');
      playgroundPane.className = 'example-playground-pane';

      playground = document.createElement('zena-playground') as ZenaPlayground;
      playground.id = `${id}-playground`;
      playground.setAttribute('vertical', '');
      playground.setAttribute('tabs', 'auto');
      if (sandboxBaseUrl) {
        playground.sandboxBaseUrl = sandboxBaseUrl;
      }
      if (zenafxBaseUrl) {
        playground.zenafxBaseUrl = zenafxBaseUrl;
      }
      if (shellBaseUrl) {
        playground.shellBaseUrl = shellBaseUrl;
      }
      playgroundPane.append(playground);

      wrapper.append(dropdownWrapper, tabsList, playgroundPane);

      // Tab list events
      tabsList.addEventListener(
        'click',
        (e) => {
          const tab = (e.target as HTMLElement).closest('button');
          const index = tab ? tabs.indexOf(tab as HTMLButtonElement) : -1;
          if (index >= 0) selectExample(index, true);
        },
        {signal},
      );

      tabsList.addEventListener(
        'keydown',
        (e: KeyboardEvent) => {
          const current = this.activeIndex;
          let nextIndex = -1;

          if (e.key === 'ArrowDown') {
            nextIndex = (current + 1) % tabs.length;
          } else if (e.key === 'ArrowUp') {
            nextIndex = (current - 1 + tabs.length) % tabs.length;
          } else if (e.key === 'Home') {
            nextIndex = 0;
          } else if (e.key === 'End') {
            nextIndex = tabs.length - 1;
          }

          if (nextIndex >= 0) {
            e.preventDefault();
            selectExample(nextIndex, true);
            tabs[nextIndex]?.focus();
          }
        },
        {signal},
      );

      select.addEventListener(
        'change',
        () => {
          selectExample(Number(select?.value), true);
        },
        {signal},
      );
    }

    this.append(wrapper);

    const syncSolutionButton = (example: ExampleItem) => {
      if (!solutionBtn) return;
      const hasSolution = Boolean(example.solutionFiles);
      solutionBtn.hidden = !hasSolution;
      if (!hasSolution) return;
      const showing = Boolean(example.showingSolution);
      solutionBtn.textContent = showing ? 'Back to My Code' : 'Show Solution';
      solutionBtn.title = showing
        ? 'Restore your code (keeps input.txt)'
        : 'Fill in the example solution (keeps input.txt)';
      solutionBtn.setAttribute('aria-pressed', String(showing));
      solutionBtn.classList.toggle('is-active', showing);
    };

    const toPlaygroundFiles = (
      example: ExampleItem,
      fileMap: Record<string, string>,
    ): Record<string, string> | SampleFile[] => {
      if (!example.hiddenFiles?.size && !example.selectedFile) {
        return {...fileMap};
      }
      return Object.entries(fileMap).map(([name, content]) => ({
        name,
        content,
        hidden: example.hiddenFiles?.has(name) || undefined,
        selected: example.selectedFile === name || undefined,
      }));
    };

    const selectExample = (index: number, updateUrl = false) => {
      if (index < 0 || index >= this.examples.length) return;
      this.activeIndex = index;

      tabs.forEach((tab, i) => {
        if (!tab) return;
        const isSelected = i === index;
        tab.setAttribute('aria-selected', String(isSelected));
        tab.tabIndex = isSelected ? 0 : -1;
      });

      if (select) {
        select.value = String(index);
      }

      const activeExample = this.examples[index];
      if (activeExample) {
        if (headerBar && headerTitle && headerDesc && headerLink) {
          const showHeader = Boolean(
            activeExample.href ||
            activeExample.description ||
            activeExample.solutionFiles ||
            storageKey,
          );
          headerBar.hidden = !showHeader;
          headerTitle.textContent = activeExample.title;
          headerDesc.textContent = activeExample.description ?? '';
          headerDesc.hidden = !activeExample.description;
          if (activeExample.href) {
            headerLink.href = activeExample.href;
            headerLink.textContent = `${activeExample.linkLabel ?? 'Open challenge'} ↗`;
            headerLink.hidden = false;
          } else {
            headerLink.hidden = true;
          }
          syncSolutionButton(activeExample);
        }
        playground.preview = !!activeExample.preview;
        playground.component = !!activeExample.component;
        playground.worldName = activeExample.worldName ?? '';
        if (activeExample.optLevel !== undefined) {
          playground.optLevel = activeExample.optLevel;
        }
        playground.server = !!activeExample.server;
        playground.zenafx = !!activeExample.zenafx;
        playground.terminal = !!activeExample.terminal;
        playground.files = toPlaygroundFiles(
          activeExample,
          activeExample.currentFiles,
        );
        playground.allowUnusedVariables = !!activeExample.allowUnused;
        playground.clearConsole();

        if (updateUrl && window.location.hash !== `#${activeExample.id}`) {
          history.pushState(null, '', `#${activeExample.id}`);
        }
      }
    };

    const syncFromHash = (smooth = true) => {
      const hash = window.location.hash;
      if (!hash) return;
      const targetId = decodeURIComponent(hash.slice(1));
      if (!targetId) return;

      const matchingIndex = this.examples.findIndex((ex) => ex.id === targetId);
      if (matchingIndex >= 0) {
        selectExample(matchingIndex, false);
        if (!isFullpage) {
          requestAnimationFrame(() => {
            this.scrollIntoView({
              block: 'start',
              behavior: smooth ? 'smooth' : 'auto',
            });
          });
        }
      }
    };

    // Track user edits per example
    playground.addEventListener(
      'files-changed',
      (e: Event) => {
        const customEvent = e as CustomEvent<{
          files?: Array<{name: string; content: string}>;
        }>;
        const currentExample = this.examples[this.activeIndex];
        if (currentExample && customEvent.detail?.files) {
          const fileMap: Record<string, string> = {};
          for (const f of customEvent.detail.files) {
            fileMap[f.name] = f.content;
          }
          currentExample.currentFiles = fileMap;
          if (currentExample.showingSolution) {
            // Keep non-solution edits (such as pasted input.txt) in storage
            // without overwriting the user's stashed code with the solution.
            saveFiles(currentExample.id, {
              ...fileMap,
              ...(currentExample.savedUserFiles ?? {}),
            });
          } else {
            saveFiles(currentExample.id, fileMap);
          }
        }
      },
      {signal},
    );

    solutionBtn?.addEventListener(
      'click',
      () => {
        const currentExample = this.examples[this.activeIndex];
        if (!currentExample?.solutionFiles) return;
        if (!currentExample.showingSolution) {
          const saved: Record<string, string> = {};
          for (const name of Object.keys(currentExample.solutionFiles)) {
            if (name in currentExample.currentFiles) {
              saved[name] = currentExample.currentFiles[name];
            }
          }
          currentExample.savedUserFiles = saved;
          currentExample.showingSolution = true;
          currentExample.currentFiles = {
            ...currentExample.currentFiles,
            ...currentExample.solutionFiles,
          };
        } else {
          const restored: Record<string, string> = {
            ...currentExample.currentFiles,
          };
          for (const name of Object.keys(currentExample.solutionFiles)) {
            if (
              currentExample.savedUserFiles &&
              name in currentExample.savedUserFiles
            ) {
              restored[name] = currentExample.savedUserFiles[name];
            } else if (name in currentExample.files) {
              restored[name] = currentExample.files[name];
            } else {
              delete restored[name];
            }
          }
          currentExample.savedUserFiles = undefined;
          currentExample.showingSolution = false;
          currentExample.currentFiles = restored;
          saveFiles(currentExample.id, restored);
        }
        syncSolutionButton(currentExample);
        playground.files = toPlaygroundFiles(
          currentExample,
          currentExample.currentFiles,
        );
        playground.clearConsole();
      },
      {signal},
    );

    resetBtn?.addEventListener(
      'click',
      () => {
        const currentExample = this.examples[this.activeIndex];
        if (!currentExample) return;
        clearSavedFiles(currentExample.id);
        currentExample.showingSolution = false;
        currentExample.savedUserFiles = undefined;
        currentExample.currentFiles = {...currentExample.files};
        syncSolutionButton(currentExample);
        playground.files = toPlaygroundFiles(
          currentExample,
          currentExample.files,
        );
        playground.clearConsole();
      },
      {signal},
    );

    // Hash sync
    window.addEventListener('hashchange', () => syncFromHash(true), {signal});
    window.addEventListener('popstate', () => syncFromHash(true), {signal});

    // Initialize with target hash or first example
    let initialIndex = 0;
    if (window.location.hash) {
      const initialTargetId = decodeURIComponent(window.location.hash.slice(1));
      const foundIdx = this.examples.findIndex(
        (ex) => ex.id === initialTargetId,
      );
      if (foundIdx >= 0) {
        initialIndex = foundIdx;
      }
    }
    selectExample(initialIndex, false);

    if (window.location.hash) {
      setTimeout(() => syncFromHash(false), 50);
    }
  }
}

customElements.define('zena-example-playground', ZenaExamplePlayground);

declare global {
  interface HTMLElementTagNameMap {
    'zena-example-playground': ZenaExamplePlayground;
  }
}
