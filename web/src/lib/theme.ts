import { createEffect, createRoot, createSignal } from 'solid-js';

/** The stored choice: follow the system, or force light or dark. */
export type ThemeChoice = 'auto' | 'light' | 'dark';
const KEY = 'boukarou-theme';

function initial(): ThemeChoice {
  try {
    const saved = localStorage.getItem(KEY);
    if (saved === 'light' || saved === 'dark' || saved === 'auto') return saved;
  } catch {
    // Private mode: follow the system.
  }
  return 'auto';
}

const media = matchMedia('(prefers-color-scheme: dark)');
const [systemDark, setSystemDark] = createSignal(media.matches);
media.addEventListener('change', (e) => setSystemDark(e.matches));

const [choice, setChoice] = createSignal<ThemeChoice>(initial());

/** What the user picked in Preferences (auto, light or dark). */
export const themeChoice = choice;
/** The theme actually shown. */
export const mode = () => (choice() === 'auto' ? (systemDark() ? 'dark' : 'light') : choice()) as 'light' | 'dark';

export function setTheme(value: ThemeChoice) {
  setChoice(value);
  try {
    localStorage.setItem(KEY, value);
  } catch {
    // Not saved; the choice still applies until the page is closed.
  }
}

createRoot(() => createEffect(() => document.documentElement.classList.toggle('dark', mode() === 'dark')));
