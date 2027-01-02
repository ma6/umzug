<script lang="ts">
  // Main window: sidebar on the macOS vibrancy material, content on an
  // opaque surface. Opens Settings and About for the native menu, because
  // only the frontend knows the translated window titles.
  import { onMount, untrack } from "svelte";
  import { invoke, isTauri } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { t } from "$lib/i18n/index.svelte";
  import { loadSettings, settings, settingsMeta } from "$lib/settings.svelte";
  import { UPDATE_FOUND, UPDATE_INSTALL, updater } from "$lib/update/updater.svelte";
  import UpdateNotice from "$lib/components/UpdateNotice.svelte";
  import PlacesList from "$lib/components/PlacesList.svelte";
  import ChooseStep from "$lib/components/ChooseStep.svelte";
  import PreviewStep from "$lib/components/PreviewStep.svelte";
  import CopyStep from "$lib/components/CopyStep.svelte";
  import ReportStep from "$lib/components/ReportStep.svelte";
  import StepList from "$lib/components/StepList.svelte";
  import { wizard } from "$lib/wizard.svelte";
  import { lastMove } from "$lib/lastmove.svelte";
  import { copying } from "$lib/copy.svelte";
  import { askToQuit, mayQuit } from "$lib/quit.svelte";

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
      listen("app://quit-requested", () => void askToQuit()),
      getCurrentWindow().onCloseRequested((event) => {
        if (mayQuit()) return;
        event.preventDefault();
        void askToQuit();
      }),
    ];
    // A move that stopped before its end is offered on the start screen.
    void lastMove.check();
    // Once, quietly, and never in development builds.
    void loadSettings().then(() => {
      if (settings.checkForUpdates && !import.meta.env.DEV) void updater.check(true);
    });
    return () => stops.forEach((stop) => void stop.then((f) => f()));
  });

  // Switched on or off in the settings, maybe with an update under way.
  const automaticUpdates = $derived(settings.checkForUpdates && settings.installUpdates);
  $effect(() => {
    void automaticUpdates;
    if (settingsMeta.loaded) untrack(() => void updater.automaticChanged());
  });

  // A restart for an update pauses the move first; it goes on afterwards.
  updater.busy = () => (copying.status === "copying" ? "running" : null);
  updater.beforeRestart = () => copying.pauseAndWait();
</script>

<div class="layout">
  <nav class="sidebar" aria-label={t("sidebar.label")}>
    <div class="titlebar" data-tauri-drag-region></div>
    <StepList />
    <UpdateNotice />
  </nav>

  <main class="content">
    <div class="titlebar" data-tauri-drag-region></div>
    <div class="page">
      {#if wizard.step === "places"}
        <PlacesList />
      {:else if wizard.step === "choose"}
        <ChooseStep />
      {:else if wizard.step === "preview"}
        <PreviewStep />
      {:else if wizard.step === "copy"}
        <CopyStep />
      {:else}
        <ReportStep />
      {/if}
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

  .page {
    padding: var(--space-5) var(--space-6);
    overflow-y: auto;
  }
</style>
