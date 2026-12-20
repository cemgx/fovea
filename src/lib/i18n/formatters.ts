import en from './en.json';
import tr from './tr.json';

export type Locale = 'en' | 'tr';

export type NestedKeyOf<T> = {
  [K in keyof T & string]: T[K] extends Record<string, unknown>
    ? `${K}.${NestedKeyOf<T[K]>}`
    : K;
}[keyof T & string];

export type TranslationKey = NestedKeyOf<typeof en>;
export type TranslationParams = Record<string, string | number>;

export const DICTIONARIES: Record<Locale, Record<string, unknown>> = {
  en,
  tr
};

export function isValidLocale(value: unknown): value is Locale {
  return value === 'en' || value === 'tr';
}

export function resolveLocaleFromTag(tag: string | null | undefined): Locale {
  if (!tag) return 'en';
  const normalized = tag.trim().toLowerCase();
  if (normalized === 'tr' || normalized.startsWith('tr-') || normalized.startsWith('tr_')) {
    return 'tr';
  }
  return 'en';
}

export function getBcp47Tag(locale: Locale): string {
  return locale === 'tr' ? 'tr-TR' : 'en-US';
}

export function lookupTranslation(
  locale: Locale,
  key: string,
  params?: TranslationParams
): string {
  const dict = DICTIONARIES[locale] ?? DICTIONARIES.en;
  const parts = key.split('.');
  let current: unknown = dict;

  for (const part of parts) {
    if (current && typeof current === 'object' && part in (current as Record<string, unknown>)) {
      current = (current as Record<string, unknown>)[part];
    } else {
      current = undefined;
      break;
    }
  }

  let text = typeof current === 'string' ? current : key;

  if (params) {
    text = text.replace(/\{(\w+)\}/g, (match, token: string) => {
      return token in params ? String(params[token]) : match;
    });
  }

  return text;
}

export function formatNumber(
  value: number,
  locale: Locale = 'en',
  options?: Intl.NumberFormatOptions
): string {
  if (!Number.isFinite(value)) return '0';
  return new Intl.NumberFormat(getBcp47Tag(locale), options).format(value);
}

export function formatDuration(totalSeconds: number, locale: Locale = 'en'): string {
  const safeSeconds =
    Number.isFinite(totalSeconds) && totalSeconds > 0 ? Math.round(totalSeconds) : 0;

  const hours = Math.floor(safeSeconds / 3600);
  const minutes = Math.floor((safeSeconds % 3600) / 60);
  const seconds = safeSeconds % 60;

  const units =
    locale === 'tr'
      ? { hr: 'sa', min: 'dk', sec: 'sn' }
      : { hr: 'hr', min: 'min', sec: 's' };

  const parts: string[] = [];
  if (hours > 0) {
    parts.push(`${hours} ${units.hr}`);
  }
  if (minutes > 0) {
    parts.push(`${minutes} ${units.min}`);
  }
  if (seconds > 0 || parts.length === 0) {
    parts.push(`${seconds} ${units.sec}`);
  }

  return parts.join(' ');
}

export function formatDate(
  date: Date | number | string,
  locale: Locale = 'en',
  options: Intl.DateTimeFormatOptions = {
    year: 'numeric',
    month: 'short',
    day: 'numeric'
  }
): string {
  const parsed = date instanceof Date ? date : new Date(date);
  if (Number.isNaN(parsed.getTime())) return '';
  return new Intl.DateTimeFormat(getBcp47Tag(locale), options).format(parsed);
}

export function formatBytes(bytes: number, locale: Locale = 'en', decimals = 1): string {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return locale === 'tr' ? '0 B' : '0 B';
  }

  const k = 1024;
  const units = ['B', 'KB', 'MB', 'GB', 'TB'] as const;
  const index = Math.min(Math.floor(Math.log(bytes) / Math.log(k)), units.length - 1);
  const value = bytes / Math.pow(k, index);
  const fractionDigits = index === 0 ? 0 : Math.max(0, decimals);

  const formatted = formatNumber(value, locale, {
    minimumFractionDigits: 0,
    maximumFractionDigits: fractionDigits
  });

  return `${formatted} ${units[index]}`;
}
