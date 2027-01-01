import { reactive } from "vue";

export type Theme = "dark" | "light";
export type Lang = "zh" | "en";

const THEME_KEY = "canvaslet.console.theme";
const LANG_KEY = "canvaslet.console.lang";

export const prefs = reactive<{ theme: Theme; lang: Lang }>({ theme: "dark", lang: "zh" });

function isTheme(value: string | null): value is Theme {
  return value === "dark" || value === "light";
}

function isLang(value: string | null): value is Lang {
  return value === "zh" || value === "en";
}

function detectTheme(): Theme {
  return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}

function detectLang(): Lang {
  return navigator.language.toLowerCase().startsWith("zh") ? "zh" : "en";
}

function applyPrefs(): void {
  const root = document.documentElement;
  root.dataset.theme = prefs.theme;
  root.dataset.lang = prefs.lang;
  root.lang = prefs.lang === "zh" ? "zh-CN" : "en";
}

export function initPrefs(): void {
  const storedTheme = localStorage.getItem(THEME_KEY);
  if (isTheme(storedTheme)) {
    prefs.theme = storedTheme;
  } else {
    prefs.theme = detectTheme();
    localStorage.setItem(THEME_KEY, prefs.theme);
  }
  const storedLang = localStorage.getItem(LANG_KEY);
  if (isLang(storedLang)) {
    prefs.lang = storedLang;
  } else {
    prefs.lang = detectLang();
    localStorage.setItem(LANG_KEY, prefs.lang);
  }

  if (import.meta.env.DEV) {
    const params = new URLSearchParams(window.location.search);
    const theme = params.get("theme");
    const lang = params.get("lang");
    if (isTheme(theme)) prefs.theme = theme;
    if (isLang(lang)) prefs.lang = lang;
  }
  applyPrefs();
}

export function setTheme(theme: Theme): void {
  prefs.theme = theme;
  localStorage.setItem(THEME_KEY, theme);
  applyPrefs();
}

export function setLang(lang: Lang): void {
  prefs.lang = lang;
  localStorage.setItem(LANG_KEY, lang);
  applyPrefs();
}
