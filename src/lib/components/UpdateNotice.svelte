<script lang="ts">
  // A quiet notice at the bottom of the sidebar when a new version is there.
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { formatPercent } from "$lib/format";
  import { i18n, t } from "$lib/i18n/index.svelte";
  import { RELEASES_URL } from "$lib/links";
  import { updater } from "$lib/update/updater.svelte";

  const update = $derived(updater.phase);

  function openNotes(event: MouseEvent) {
    event.preventDefault();
    void openUrl(RELEASES_URL);
  }
</script>

{#if update.name === "available" || update.name === "prepared" || update.name === "downloading" || update.name === "ready" || (update.name === "failed" && update.version)}
  <section class="update" aria-labelledby="sidebar-update-title">
    <h2 id="sidebar-update-title" class="update__title">
      {t(update.name === "prepared" ? "update.onQuit" : "update.available", { version: update.version ?? "" })}
    </h2>
    {#if update.name === "downloading"}
      <p class="update__state text-secondary">
        {t("update.downloading", {
          version: update.version,
          percent: update.ratio === null ? "" : formatPercent(update.ratio, i18n.locale),
        }).trim()}
      </p>
      <progress max="1" value={update.ratio ?? undefined} aria-labelledby="sidebar-update-title"></progress>
    {:else if update.name === "ready"}
      <p class="update__state text-secondary">{t("update.restarting")}</p>
    {:else}
      {#if update.name === "failed"}
        <p class="update__state update__error">{update.message}</p>
      {/if}
      <div class="update__actions">
        <button class="button" type="button" onclick={() => void updater.install()}>
          {t(update.name === "failed" ? "update.retry" : update.name === "prepared" ? "update.restartNow" : "update.install")}
        </button>
        <a href={RELEASES_URL} title={t("about.opensInBrowser")} onclick={openNotes}>{t("update.notes")}</a>
      </div>
    {/if}
  </section>
{/if}

<style>
  .update {
    display: grid;
    gap: var(--space-2);
    margin-top: auto;
    padding: var(--space-3);
    border-radius: var(--radius);
    background: var(--surface-raised);
    box-shadow: 0 0 0 var(--border-width) var(--separator);
    font-size: var(--font-size-sm);
  }

  .update__title {
    font-size: inherit;
    font-weight: var(--font-weight-semibold);
  }

  .update__state {
    margin: 0;
  }

  .update__error {
    color: var(--status-error);
  }

  .update progress {
    width: 100%;
  }

  .update__actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2) var(--space-3);
  }

  .update__actions a {
    color: var(--accent-ink);
  }
</style>
