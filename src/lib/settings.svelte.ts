// App-wide settings, persisted with tauri-plugin-store and shared between all
// windows. Changes in one window reach the others through onKeyChange.
//
// A new setting: add it to Settings, validators and DEFAULT_SETTINGS. Every
// value read from the store is validated; an invalid one keeps the default.

import { isTauri } from "@tauri-apps/api/core";
import { LazyStore } from "@tauri-apps/plugin-store";

/** Light or dark; "system" follows the operating system. */
export type ColourScheme = "system" | "light" | "dark";
export const COLOUR_SCHEMES: readonly ColourScheme[] = ["system", "light", "dark"];

/** Language of the interface; "system" follows the operating system. */
export type UiLanguage = "system" | "de" | "en";
export const UI_LANGUAGES: readonly UiLanguage[] = ["system", "de", "en"];

export interface Settings {
  colourScheme: ColourScheme;
  uiLanguage: UiLanguage;
  /** Ask GitHub for a new version at launch. */
  checkForUpdates: boolean;
  /** Download a new version by itself and install it on quit; needs checkForUpdates. */
  installUpdates: boolean;
}

const oneOf =
  <T>(values: readonly T[]) =>
  (value: unknown): value is T =>
    (values as readonly unknown[]).includes(value);

const isBoolean = (value: unknown): value is boolean => typeof value === "boolean";

const validators: { [K in keyof Settings]: (value: unknown) => value is Settings[K] } = {
  colourScheme: oneOf<ColourScheme>(COLOUR_SCHEMES),
  uiLanguage: oneOf<UiLanguage>(UI_LANGUAGES),
  checkForUpdates: isBoolean,
  installUpdates: isBoolean,
};

/** Former settings, deleted from the store at launch. */
const REMOVED: readonly string[] = [];

/** Values theme-init.js reads before the first paint. */
const MIRRORED: readonly (keyof Settings)[] = ["colourScheme", "uiLanguage"];

/**
 * Mirrored into localStorage, because the store can only be read
 * asynchronously and theme-init.js must run before the first paint.
 */
function mirror<K extends keyof Settings>(key: K, value: Settings[K]) {
  if (!MIRRORED.includes(key)) return;
  try {
    localStorage.setItem(key, String(value));
  } catch {
    // Private mode or storage disabled: only the first paint is affected.
  }
}

export const DEFAULT_SETTINGS: Settings = {
  colourScheme: "system",
  uiLanguage: "system",
  checkForUpdates: true,
  installUpdates: true,
};

export const settings = $state<Settings>(structuredClone(DEFAULT_SETTINGS));

/** Whether the store was read. */
export const settingsMeta = $state({ loaded: !isTauri() });

const store = isTauri() ? new LazyStore("settings.json") : null;

function isValid<K extends keyof Settings>(key: K, value: unknown): value is Settings[K] {
  return validators[key](value);
}

function apply<K extends keyof Settings>(key: K, value: unknown) {
  if (isValid(key, value)) {
    settings[key] = value;
    mirror(key, value);
  }
}

let loading: Promise<void> | null = null;

/** Reads the stored settings once; later calls wait for the same read. */
export function loadSettings(): Promise<void> {
  loading ??= read();
  return loading;
}

async function read(): Promise<void> {
  if (!store) return;
  await dropRemoved(store);
  for (const key of Object.keys(validators) as (keyof Settings)[]) {
    apply(key, await store.get(key));
    await store.onKeyChange(key, (v) => apply(key, v));
  }
  settingsMeta.loaded = true;
}

async function dropRemoved(s: LazyStore): Promise<void> {
  let changed = false;
  for (const key of REMOVED) {
    if (await s.delete(key)) changed = true;
    try {
      localStorage.removeItem(key);
    } catch {
      // storage disabled: nothing to remove
    }
  }
  if (changed) await s.save();
}

export async function setSetting<K extends keyof Settings>(key: K, value: Settings[K]): Promise<void> {
  apply(key, value);
  if (store) {
    await store.set(key, value);
    await store.save();
  }
}
