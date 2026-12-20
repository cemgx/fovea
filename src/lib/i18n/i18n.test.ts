import { describe, expect, it } from 'vitest';
import en from './en.json';
import tr from './tr.json';
import {
  formatBytes,
  formatDuration,
  formatNumber,
  lookupTranslation,
  resolveLocaleFromTag
} from './formatters';

function flattenKeys(obj: Record<string, unknown>, prefix = ''): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [key, value] of Object.entries(obj)) {
    const fullKey = prefix ? `${prefix}.${key}` : key;
    if (value && typeof value === 'object' && !Array.isArray(value)) {
      Object.assign(out, flattenKeys(value as Record<string, unknown>, fullKey));
    } else if (typeof value === 'string') {
      out[fullKey] = value;
    } else {
      throw new Error(`Unexpected non-string translation leaf at "${fullKey}"`);
    }
  }
  return out;
}

function extractPlaceholders(text: string): string[] {
  const matches = text.match(/\{(\w+)\}/g) ?? [];
  return [...new Set(matches)].sort();
}

describe('i18n dictionaries (en.json & tr.json)', () => {
  const enFlat = flattenKeys(en);
  const trFlat = flattenKeys(tr);

  it('has 100% identical key sets in en.json and tr.json', () => {
    const enKeys = Object.keys(enFlat).sort();
    const trKeys = Object.keys(trFlat).sort();
    expect(trKeys).toEqual(enKeys);
    expect(enKeys.length).toBeGreaterThan(40);
  });

  it('has no empty or whitespace-only values in either locale', () => {
    for (const [key, value] of Object.entries(enFlat)) {
      expect(value.trim(), `en.json key "${key}" must not be empty`).not.toBe('');
    }
    for (const [key, value] of Object.entries(trFlat)) {
      expect(value.trim(), `tr.json key "${key}" must not be empty`).not.toBe('');
    }
  });

  it('preserves identical interpolation placeholders across locales', () => {
    for (const key of Object.keys(enFlat)) {
      const enVars = extractPlaceholders(enFlat[key]);
      const trVars = extractPlaceholders(trFlat[key]);
      expect(trVars, `Placeholder mismatch for "${key}"`).toEqual(enVars);
    }
  });
});

describe('i18n locale detection & lookup', () => {
  it('maps Turkish locale tags to tr and everything else to en', () => {
    expect(resolveLocaleFromTag('tr')).toBe('tr');
    expect(resolveLocaleFromTag('tr-TR')).toBe('tr');
    expect(resolveLocaleFromTag('TR_tr')).toBe('tr');
    expect(resolveLocaleFromTag('en-US')).toBe('en');
    expect(resolveLocaleFromTag('de-DE')).toBe('en');
    expect(resolveLocaleFromTag(undefined)).toBe('en');
  });

  it('interpolates parameters cleanly in both languages', () => {
    expect(lookupTranslation('en', 'status.frames', { current: 120, total: 300 })).toBe(
      '120 / 300 frames'
    );
    expect(lookupTranslation('tr', 'status.frames', { current: 120, total: 300 })).toBe(
      '120 / 300 kare'
    );
  });
});

describe('formatDuration', () => {
  it('formats minutes and seconds cleanly in English and Turkish', () => {
    expect(formatDuration(260, 'en')).toBe('4 min 20 s');
    expect(formatDuration(260, 'tr')).toBe('4 dk 20 sn');
  });

  it('handles seconds-only, exact minutes, hours, and zero safely', () => {
    expect(formatDuration(0, 'en')).toBe('0 s');
    expect(formatDuration(0, 'tr')).toBe('0 sn');
    expect(formatDuration(-15, 'tr')).toBe('0 sn');
    expect(formatDuration(45, 'en')).toBe('45 s');
    expect(formatDuration(45, 'tr')).toBe('45 sn');
    expect(formatDuration(120, 'en')).toBe('2 min');
    expect(formatDuration(120, 'tr')).toBe('2 dk');
    expect(formatDuration(3905, 'en')).toBe('1 hr 5 min 5 s');
    expect(formatDuration(3905, 'tr')).toBe('1 sa 5 dk 5 sn');
  });
});

describe('formatNumber & formatBytes', () => {
  it('formats locale-aware numbers and byte sizes', () => {
    expect(formatNumber(1234.5, 'en')).toBe('1,234.5');
    expect(formatNumber(1234.5, 'tr')).toBe('1.234,5');
    expect(formatBytes(0, 'en')).toBe('0 B');
    expect(formatBytes(1536 * 1024, 'en')).toBe('1.5 MB');
    expect(formatBytes(1536 * 1024, 'tr')).toBe('1,5 MB');
  });
});
