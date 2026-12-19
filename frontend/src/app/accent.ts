export type Accent = 'amber' | 'green' | 'cyan' | 'magenta' | 'white';

export const ACCENTS: readonly { id: Accent; label: string; note: string }[] = [
  { id: 'amber', label: 'Amber', note: 'Warm P3 phosphor, easy on the eyes at night.' },
  { id: 'green', label: 'Green', note: 'Classic P1 terminal green.' },
  { id: 'cyan', label: 'Cyan', note: 'Cool blue-green, like an early graphics display.' },
  { id: 'magenta', label: 'Magenta', note: 'Neon pink from the synth era.' },
  { id: 'white', label: 'White', note: 'Paper-white P4, the most neutral of the set.' },
];

const KEY = 'a1152.accent';
const FALLBACK: Accent = 'amber';

export function readAccent(): Accent {
  try {
    const saved = localStorage.getItem(KEY);
    return ACCENTS.find((accent) => accent.id === saved)?.id ?? FALLBACK;
  } catch {
    return FALLBACK;
  }
}

export function applyAccent(accent: Accent): void {
  document.documentElement.dataset['accent'] = accent;
}

export function saveAccent(accent: Accent): void {
  applyAccent(accent);
  try {
    localStorage.setItem(KEY, accent);
  } catch {
    // The color still applies for this visit.
  }
}
