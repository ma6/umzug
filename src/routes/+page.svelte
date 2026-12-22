<script lang="ts">
  // Main window: sidebar on the macOS vibrancy material, content on an
  // opaque surface. Opens Settings and About for the native menu, because
  // only the frontend knows the translated window titles.
  import { onMount } from "svelte";
  import { invoke, isTauri } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { t } from "$lib/i18n/index.svelte";
  import { loadSettings, settings } from "$lib/settings.svelte";
  import { UPDATE_FOUND, UPDATE_INSTALL, updater } from "$lib/update/updater.svelte";
  import UpdateNotice from "$lib/components/UpdateNotice.svelte";

  function openSettings() {
    void invoke("open_settings", { title: t("settings.title") });
  }

  function openAbout() {
    void invoke("open_about", { title: t("about.title") });
  }

  /** "Install" in Settings: come to the front, then install as usual. */
  async function installFromSettings() {
    const win = getCurrentWindow();
    await win.unminimize();
    await win.show();
    await win.setFocus();
    await updater.installRequested();
  }

  onMount(() => {
    if (!isTauri()) return;
    const stops = [
      listen("menu://open-settings", openSettings),
      listen("menu://open-about", openAbout),
      listen(UPDATE_FOUND, () => void updater.check(true)),
      listen(UPDATE_INSTALL, () => void installFromSettings()),
    ];
    // Once, quietly, and never in development builds.
    void loadSettings().then(() => {
      if (settings.checkForUpdates && !import.meta.env.DEV) void updater.check(true);
    });
    return () => stops.forEach((stop) => void stop.then((f) => f()));
  });

  // Tell the updater about work a restart would lose:
  // updater.busy = () => (running ? "running" : unsaved ? "unsaved" : null);
  // updater.beforeRestart = async () => { await save(); };
</script>

<div class="layout">
  <nav class="sidebar" aria-label={t("sidebar.label")}>
    <div class="titlebar" data-tauri-drag-region></div>
    <UpdateNotice />
  </nav>

  <main class="content">
    <div class="titlebar" data-tauri-drag-region></div>
    <div class="empty">
      <h1>{t("home.title")}</h1>
      <p class="text-secondary">{t("home.empty")}</p>
      <button class="button button--primary" type="button" onclick={openSettings}>{t("home.openSettings")}</button>
    </div>
  </main>
</div>

<style>
  .layout {
    display: grid;
    grid-template-columns: var(--sidebar-width) minmax(0, 1fr);
    height: 100vh;
  }

  .sidebar {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: 0 var(--space-3) var(--space-4);
    background: var(--sidebar);
    border-right: var(--border-width) solid var(--separator);
    min-height: 0;
    overflow-y: auto;
  }

  .titlebar {
    height: var(--titlebar-height);
    flex: none;
  }

  .content {
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--surface);
  }

  .empty {
    display: grid;
    justify-items: start;
    gap: var(--space-3);
    padding: var(--space-5) var(--space-6);
  }
</style>
