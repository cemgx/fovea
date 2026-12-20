export {
  DICTIONARIES,
  getBcp47Tag,
  isValidLocale,
  lookupTranslation,
  resolveLocaleFromTag,
  type Locale,
  type TranslationKey,
  type TranslationParams
} from './formatters';

export {
  i18n,
  initI18n,
  setLocale,
  t,
  formatNumber,
  formatDuration,
  formatDate,
  formatBytes
} from './i18n.svelte';
