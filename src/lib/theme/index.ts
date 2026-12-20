export {
  PALETTES,
  PALETTE_IDS,
  isValidPaletteId,
  isValidThemeMode,
  type PaletteId,
  type PaletteMeta,
  type ResolvedTheme,
  type ThemeMode
} from './palettes';

export {
  theme,
  initTheme,
  setThemeMode,
  setPalette,
  toggleTheme,
  extractOrigin,
  type RippleOrigin
} from './theme.svelte';
