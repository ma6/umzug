<script lang="ts">
  import "$lib/styles/tokens.css";
  import "$lib/styles/platform/macos.css";
  import "$lib/styles/base.css";

  import { onMount, type Snippet } from "svelte";
  import { isTauri, invoke } from "@tauri-apps/api/core";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { i18n, setSystemLocaleTag, systemLocale } from "$lib/i18n/index.svelte";
  import { loadSettings, settings, settingsMeta } from "$lib/settings.svelte";
  import { applyColourScheme } from "$lib/theme";
  import { detectPlatform } from "$lib/platform";
  import { announcer } from "$lib/announcer.svelte";

  let { children }: { children: Snippet } = $props();

  onMount(() => {
    document.documentElement.dataset.platform = detectPlatform();
    // The webview needs the system language from Rust, because
    // navigator.language follows the app bundle.
    if (isTauri()) void invoke<string>("system_locale").then(setSystemLocaleTag);
    void loadSettings();
  });

  // Colour scheme and language; other windows follow via onKeyChange.
  $effect(() => applyColourScheme(settings.colourScheme));

  $effect(() => {
    i18n.locale = settings.uiLanguage === "system" ? systemLocale() : settings.uiLanguage;
  });

  // Rust builds the menu in the system language at start; the main window
  // rebuilds it when the language differs or changes.
  let menuLocale: string | null = null;
  $effect(() => {
    const locale = i18n.locale;
    if (!isTauri() || !settingsMeta.loaded || getCurrentWindow().label !== "main") return;
    if (menuLocale === null && locale === systemLocale()) {
      menuLocale = locale;
      return;
    }
    if (locale === menuLocale) return;
    menuLocale = locale;
    void invoke("set_menu_language", { lang: locale });
  });
</script>

<div class="visually-hidden" role="status" aria-live="polite">{announcer.message}</div>

{@render children()}
