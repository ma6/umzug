<script lang="ts">
  // Settings › Updates: check at launch, installing by itself, the installed version and a
  // check by hand. "Install" hands over to the main window: only it
  // knows about running and unsaved work and asks before the restart.
  import { onMount } from "svelte";
  import { getVersion } from "@tauri-apps/api/app";
  import { isTauri } from "@tauri-apps/api/core";
  import { emitTo } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { t } from "$lib/i18n/index.svelte";
  import { RELEASES_URL } from "$lib/links";
  import { setSetting, settings } from "$lib/settings.svelte";
  import { UPDATE_FOUND, UPDATE_INSTALL, updater } from "$lib/update/updater.svelte";

  let version = $state("");
  onMount(() => {
    if (isTauri()) void getVersion().then((v) => (version = v));
  });

  /** The main window shows the notice and installs. */
  async function checkNow() {
    await updater.check(false);
    if (updater.phase.name === "available" && isTauri()) await emitTo("main", UPDATE_FOUND);
  }

  /** The main window comes to the front and installs; settings close. */
  async function install() {
    if (!isTauri()) return;
    await emitTo("main", UPDATE_INSTALL);
    await getCurrentWindow().close();
  }

  function openNotes(event: MouseEvent) {
    event.preventDefault();
    void openUrl(RELEASES_URL);
  }

  const phase = $derived(updater.phase);
  const installable = $derived(phase.name === "available" || (phase.name === "failed" && phase.version !== null));
  const result = $derived.by(() => {
    switch (phase.name) {
      case "checking":
        return t("update.checking");
      case "current":
        return t("update.upToDate");
      case "available":
      case "preparing":
      case "prepared":
      case "downloading":
      case "ready":
        return `${t("update.available", { version: phase.version })}.`;
      case "failed":
        return phase.version === null ? phase.message : t("update.available", { version: phase.version });
      default:
        return "";
    }
  });
</script>

<section class="pane" aria-labelledby="updates-title">
  <h2 id="updates-title">{t("update.title")}</h2>
  <p class="text-secondary">{t("update.intro")}</p>

  <ul class="rows">
    <li class="row">
      <div class="row__text">
        <label class="row__label" for="updates-auto">{t("update.auto.label")}</label>
        <p class="row__hint" id="updates-auto-hint">{t("update.auto.hint")}</p>
      </div>
      <input
        id="updates-auto"
        type="checkbox"
        class="switch"
        role="switch"
        checked={settings.checkForUpdates}
        aria-describedby="updates-auto-hint"
        onchange={(e) => setSetting("checkForUpdates", e.currentTarget.checked)}
      />
    </li>

    <li class="row">
      <div class="row__text">
        <label class="row__label" for="updates-install">{t("update.installAuto.label")}</label>
        <p class="row__hint" id="updates-install-hint">{t("update.installAuto.hint")}</p>
      </div>
      <input
        id="updates-install"
        type="checkbox"
        class="switch"
        role="switch"
        checked={settings.checkForUpdates && settings.installUpdates}
        disabled={!settings.checkForUpdates}
        aria-describedby="updates-install-hint"
        onchange={(e) => setSetting("installUpdates", e.currentTarget.checked)}
      />
    </li>

    <li class="row">
      <div class="row__text">
        <span class="row__label">{version ? t("update.current", { version }) : ""}</span>
        <p class="row__hint" role="status">{result}</p>
        {#if updater.version}
          <a class="row__hint" href={RELEASES_URL} title={t("about.opensInBrowser")} onclick={openNotes}>{t("update.notes")}</a>
        {/if}
      </div>
      <div class="row__actions">
        {#if installable}
          <button class="button" type="button" onclick={() => void install()}>{t("update.install")}</button>
        {/if}
        <button
          class="button"
          type="button"
          disabled={phase.name === "checking" || phase.name === "downloading" || phase.name === "ready"}
          onclick={() => void checkNow()}
        >
          {t("update.checkNow")}
        </button>
      </div>
    </li>
  </ul>
</section>

<style>
  .row__text a {
    justify-self: start;
    color: var(--accent-ink);
  }
</style>
