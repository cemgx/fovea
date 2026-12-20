import { invoke } from '@tauri-apps/api/core';
import {
  formatBytes as formatBytesForLocale,
  formatDate as formatDateForLocale,
  formatDuration as formatDurationForLocale,
  formatNumber as formatNumberForLocale,
  isValidLocale,
  lookupTranslation,
  resolveLocaleFromTag,
  type Locale,
  type TranslationKey,
  type TranslationParams
} from './formatters';

const STORAGE_LOCALE_KEY = 'fovea.locale';

let currentLocale = $state<Locale>('en');
let switching = $state<boolean>(false);
let switchTimer: ReturnType<typeof setTimeout> | null = null;

export const i18n = {
  get locale(): Locale {
    return currentLocale;
  },
  get switching(): boolean {
    return switching;
  }
};

function isTauriRuntime(): boolean {
  return (
    typeof window !== 'undefined' &&
    '__TAURI_INTERNALS__' in (window as unknown as Record<string, unknown>)
  );
}

function applyLangAttribute(locale: Locale): void {
  if (typeof document !== 'undefined') {
    document.documentElement.lang = locale;
  }
}

function readPersistedLocale(): Locale | null {
  try {
    if (typeof localStorage !== 'undefined') {
      const stored = localStorage.getItem(STORAGE_LOCALE_KEY);
      if (isValidLocale(stored)) return stored;
    }
  } catch {
    // Ignore storage errors
  }
  return null;
}

function persistLocale(locale: Locale): void {
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(STORAGE_LOCALE_KEY, locale);
    }
  } catch {
    // Ignore storage errors
  }
}

async function detectSystemLocale(): Promise<Locale> {
  if (isTauriRuntime()) {
    try {
      const systemTag = await invoke<string>('get_system_locale');
      if (systemTag) {
        return resolveLocaleFromTag(systemTag);
      }
    } catch {
      // Fall back to browser navigator.language
    }
  }

  if (typeof navigator !== 'undefined') {
    const navTag = navigator.language || navigator.languages?.[0];
    return resolveLocaleFromTag(navTag);
  }

  return 'en';
}

export async function initI18n(): Promise<Locale> {
  const saved = readPersistedLocale();
  if (saved) {
    currentLocale = saved;
    applyLangAttribute(saved);
    return saved;
  }

  // Immediate synchronous best-effort guess from navigator before async Tauri call
  if (typeof navigator !== 'undefined') {
    const initialGuess = resolveLocaleFromTag(navigator.language);
    currentLocale = initialGuess;
    applyLangAttribute(initialGuess);
  }

  const detected = await detectSystemLocale();
  currentLocale = detected;
  applyLangAttribute(detected);
  return detected;
}

export function setLocale(nextLocale: Locale): void {
  if (!isValidLocale(nextLocale) || nextLocale === currentLocale) return;

  const reducedMotion =
    typeof window !== 'undefined' &&
    window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;

  if (switchTimer) {
    clearTimeout(switchTimer);
    switchTimer = null;
  }

  if (reducedMotion || typeof document === 'undefined') {
    currentLocale = nextLocale;
    persistLocale(nextLocale);
    applyLangAttribute(nextLocale);
    return;
  }

  // Subtle GPU-only opacity micro-transition on language swap
  switching = true;
  currentLocale = nextLocale;
  persistLocale(nextLocale);
  applyLangAttribute(nextLocale);

  switchTimer = setTimeout(() => {
    switching = false;
    switchTimer = null;
  }, 140);
}

export function t(key: TranslationKey, params?: TranslationParams): string {
  return lookupTranslation(currentLocale, key, params);
}

export function formatNumber(
  value: number,
  options?: Intl.NumberFormatOptions,
  locale: Locale = currentLocale
): string {
  return formatNumberForLocale(value, locale, options);
}

export function formatDuration(totalSeconds: number, locale: Locale = currentLocale): string {
  return formatDurationForLocale(totalSeconds, locale);
}

export function formatDate(
  date: Date | number | string,
  options?: Intl.DateTimeFormatOptions,
  locale: Locale = currentLocale
): string {
  return formatDateForLocale(date, locale, options);
}

export function formatBytes(
  bytes: number,
  decimals = 1,
  locale: Locale = currentLocale
): string {
  return formatBytesForLocale(bytes, locale, decimals);
}
