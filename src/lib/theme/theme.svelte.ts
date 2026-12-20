import { invoke } from '@tauri-apps/api/core';
import {
  isValidPaletteId,
  isValidThemeMode,
  PALETTES,
  type PaletteId,
  type ResolvedTheme,
  type ThemeMode
} from './palettes';

const STORAGE_MODE_KEY = 'fovea.theme.mode';
const STORAGE_PALETTE_KEY = 'fovea.theme.palette';

export interface RippleOrigin {
  x: number;
  y: number;
}

interface ViewTransitionLike {
  ready: Promise<void>;
  finished: Promise<void>;
}

type DocumentWithTransition = Document & {
  startViewTransition?: (callback: () => void | Promise<void>) => ViewTransitionLike;
};

let mode = $state<ThemeMode>('system');
let palette = $state<PaletteId>('modern');
let systemPrefersDark = $state<boolean>(false);
let initialized = false;
let mediaQuery: MediaQueryList | null = null;

const resolved = $derived<ResolvedTheme>(
  mode === 'system' ? (systemPrefersDark ? 'dark' : 'light') : mode
);

const isDark = $derived<boolean>(resolved === 'dark');

const activePaletteMeta = $derived(
  PALETTES.find((p) => p.id === palette) ?? PALETTES[0]
);

export const theme = {
  get mode(): ThemeMode {
    return mode;
  },
  get palette(): PaletteId {
    return palette;
  },
  get resolved(): ResolvedTheme {
    return resolved;
  },
  get isDark(): boolean {
    return isDark;
  },
  get paletteMeta() {
    return activePaletteMeta;
  }
};

function isTauriRuntime(): boolean {
  return (
    typeof window !== 'undefined' &&
    '__TAURI_INTERNALS__' in (window as unknown as Record<string, unknown>)
  );
}

async function syncTauriWindowTheme(dark: boolean | null): Promise<void> {
  if (!isTauriRuntime()) return;
  try {
    await invoke('set_window_theme', { dark });
  } catch {
    // Graceful no-op outside Tauri or if command is unavailable
  }
}

async function querySystemPrefersDark(): Promise<boolean> {
  if (isTauriRuntime()) {
    try {
      const osDark = await invoke<boolean>('get_system_theme');
      if (typeof osDark === 'boolean') return osDark;
    } catch {
      // Fallback to matchMedia below
    }
  }
  if (typeof window !== 'undefined' && window.matchMedia) {
    return window.matchMedia('(prefers-color-scheme: dark)').matches;
  }
  return false;
}

function applyDomAttributes(nextResolved: ResolvedTheme, nextPalette: PaletteId): void {
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  root.setAttribute('data-theme', nextResolved);
  root.setAttribute('data-palette', nextPalette);
  root.style.colorScheme = nextResolved;
  if (isTauriRuntime()) {
    root.setAttribute('data-mica', 'true');
  }
}

function prefersReducedMotion(): boolean {
  if (typeof window === 'undefined' || !window.matchMedia) return true;
  return window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

function runWithCircularRipple(applyUpdate: () => void, origin?: RippleOrigin): void {
  if (typeof document === 'undefined' || typeof window === 'undefined') {
    applyUpdate();
    return;
  }

  const doc = document as DocumentWithTransition;
  if (!doc.startViewTransition || prefersReducedMotion()) {
    applyUpdate();
    return;
  }

  const x = origin?.x ?? window.innerWidth / 2;
  const y = origin?.y ?? window.innerHeight / 2;
  const maxRadius = Math.hypot(
    Math.max(x, window.innerWidth - x),
    Math.max(y, window.innerHeight - y)
  );

  try {
    const transition = doc.startViewTransition(() => {
      applyUpdate();
    });

    transition.ready
      .then(() => {
        document.documentElement.animate(
          {
            clipPath: [
              `circle(0px at ${x}px ${y}px)`,
              `circle(${maxRadius}px at ${x}px ${y}px)`
            ]
          },
          {
            duration: 380,
            easing: 'cubic-bezier(0.22, 1, 0.36, 1)',
            pseudoElement: '::view-transition-new(root)'
          }
        );
      })
      .catch(() => {
        // Fallback already applied synchronously inside callback
      });
  } catch {
    applyUpdate();
  }
}

function persist(key: string, value: string): void {
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(key, value);
    }
  } catch {
    // Ignore storage quota or private mode errors
  }
}

function readPersisted(key: string): string | null {
  try {
    if (typeof localStorage !== 'undefined') {
      return localStorage.getItem(key);
    }
  } catch {
    // Ignore storage errors
  }
  return null;
}

function computeResolved(targetMode: ThemeMode, sysDark: boolean): ResolvedTheme {
  return targetMode === 'system' ? (sysDark ? 'dark' : 'light') : targetMode;
}

export function initTheme(): () => void {
  if (typeof window === 'undefined') {
    return () => {};
  }

  const savedMode = readPersisted(STORAGE_MODE_KEY);
  const savedPalette = readPersisted(STORAGE_PALETTE_KEY);

  if (isValidThemeMode(savedMode)) {
    mode = savedMode;
  }
  if (isValidPaletteId(savedPalette)) {
    palette = savedPalette;
  }

  mediaQuery = window.matchMedia('(prefers-color-scheme: dark)');
  systemPrefersDark = mediaQuery.matches;

  const currentResolved = computeResolved(mode, systemPrefersDark);
  applyDomAttributes(currentResolved, palette);
  void syncTauriWindowTheme(mode === 'system' ? null : currentResolved === 'dark');

  if (isTauriRuntime()) {
    void querySystemPrefersDark().then((osDark) => {
      systemPrefersDark = osDark;
      if (mode === 'system') {
        const nextResolved = computeResolved('system', osDark);
        applyDomAttributes(nextResolved, palette);
        void syncTauriWindowTheme(null);
      }
    });
  }

  const handleMediaChange = (event: MediaQueryListEvent) => {
    void (async () => {
      const osDark = isTauriRuntime() ? await querySystemPrefersDark() : event.matches;
      systemPrefersDark = osDark;
      if (mode === 'system') {
        const nextResolved = computeResolved(mode, systemPrefersDark);
        applyDomAttributes(nextResolved, palette);
        void syncTauriWindowTheme(null);
      }
    })();
  };

  if (!initialized) {
    initialized = true;
    mediaQuery.addEventListener('change', handleMediaChange);
  }

  return () => {
    mediaQuery?.removeEventListener('change', handleMediaChange);
    initialized = false;
  };
}

export function setThemeMode(nextMode: ThemeMode, origin?: RippleOrigin): void {
  if (!isValidThemeMode(nextMode)) return;

  if (nextMode === 'system' && isTauriRuntime()) {
    const prevResolved = computeResolved(mode, systemPrefersDark);
    mode = 'system';
    persist(STORAGE_MODE_KEY, 'system');
    void (async () => {
      await syncTauriWindowTheme(null);
      const osDark = await querySystemPrefersDark();
      if (mode !== 'system') return;
      systemPrefersDark = osDark;
      const nextResolved = computeResolved('system', osDark);
      const commitSystem = () => {
        applyDomAttributes(nextResolved, palette);
      };
      if (prevResolved !== nextResolved) {
        runWithCircularRipple(commitSystem, origin);
      } else {
        commitSystem();
      }
    })();
    return;
  }

  const prevResolved = computeResolved(mode, systemPrefersDark);
  const nextResolved = computeResolved(nextMode, systemPrefersDark);

  const commit = () => {
    mode = nextMode;
    persist(STORAGE_MODE_KEY, nextMode);
    applyDomAttributes(nextResolved, palette);
    void syncTauriWindowTheme(nextMode === 'system' ? null : nextResolved === 'dark');
  };

  if (prevResolved !== nextResolved) {
    runWithCircularRipple(commit, origin);
  } else {
    commit();
  }
}

export function setPalette(nextPalette: PaletteId, origin?: RippleOrigin): void {
  if (!isValidPaletteId(nextPalette) || nextPalette === palette) return;
  const currentResolved = computeResolved(mode, systemPrefersDark);

  runWithCircularRipple(() => {
    palette = nextPalette;
    persist(STORAGE_PALETTE_KEY, nextPalette);
    applyDomAttributes(currentResolved, nextPalette);
  }, origin);
}

export function toggleTheme(origin?: RippleOrigin): void {
  const nextMode: ThemeMode = resolved === 'dark' ? 'light' : 'dark';
  setThemeMode(nextMode, origin);
}

export function extractOrigin(event?: MouseEvent | PointerEvent): RippleOrigin | undefined {
  if (!event) return undefined;
  if (event.clientX === 0 && event.clientY === 0 && event.currentTarget instanceof HTMLElement) {
    const rect = event.currentTarget.getBoundingClientRect();
    return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
  }
  return { x: event.clientX, y: event.clientY };
}
