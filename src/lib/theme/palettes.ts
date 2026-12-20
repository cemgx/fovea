export type ThemeMode = 'system' | 'light' | 'dark';
export type ResolvedTheme = 'light' | 'dark';
export type PaletteId = 'modern' | 'spectrum' | 'cadmium' | 'neon-lime' | 'mono';

export interface PaletteMeta {
  id: PaletteId;
  nameKey:
    | 'palettes.modern.name'
    | 'palettes.spectrum.name'
    | 'palettes.cadmium.name'
    | 'palettes.neonLime.name'
    | 'palettes.mono.name';
  descriptionKey:
    | 'palettes.modern.description'
    | 'palettes.spectrum.description'
    | 'palettes.cadmium.description'
    | 'palettes.neonLime.description'
    | 'palettes.mono.description';
  swatches: readonly [string, string, string, string];
}

export const PALETTES: readonly PaletteMeta[] = [
  {
    id: 'modern',
    nameKey: 'palettes.modern.name',
    descriptionKey: 'palettes.modern.description',
    swatches: ['#F5F5F7', '#1D1D1F', '#AAAAAA', '#007AFF']
  },
  {
    id: 'spectrum',
    nameKey: 'palettes.spectrum.name',
    descriptionKey: 'palettes.spectrum.description',
    swatches: ['#E40303', '#FFED00', '#008026', '#004DFF']
  },
  {
    id: 'cadmium',
    nameKey: 'palettes.cadmium.name',
    descriptionKey: 'palettes.cadmium.description',
    swatches: ['#FFF600', '#00FF76', '#0009FF', '#FF0088']
  },
  {
    id: 'neon-lime',
    nameKey: 'palettes.neonLime.name',
    descriptionKey: 'palettes.neonLime.description',
    swatches: ['#09090B', '#18181B', '#D1FF00', '#0095FF']
  },
  {
    id: 'mono',
    nameKey: 'palettes.mono.name',
    descriptionKey: 'palettes.mono.description',
    swatches: ['#09090B', '#3F3F46', '#A1A1AA', '#F5F5F7']
  }
] as const;

export const PALETTE_IDS: readonly PaletteId[] = PALETTES.map((p) => p.id);

export function isValidPaletteId(value: unknown): value is PaletteId {
  return typeof value === 'string' && (PALETTE_IDS as readonly string[]).includes(value);
}

export function isValidThemeMode(value: unknown): value is ThemeMode {
  return value === 'system' || value === 'light' || value === 'dark';
}
