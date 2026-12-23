<script lang="ts">
  // Connecting a personal OneDrive, in the main window: sign in with
  // Microsoft in the browser, then the account appears in the list.
  import { t } from "$lib/i18n/index.svelte";
  import { onedrive } from "$lib/onedrive.svelte";

  const phase = $derived(onedrive.phase);

  /** Puts the keyboard on the button that goes on. */
  function focus(node: HTMLElement) {
    node.focus();
  }
</script>

{#if phase.name !== "idle"}
  <section class="connect" aria-labelledby="onedrive-title">
    <h2 id="onedrive-title">{phase.name === "intro" ? t("onedrive.intro.title") : t("onedrive.browser.title")}</h2>
    {#if phase.name === "intro"}
      <p>{t("onedrive.intro.browser")}</p>
      <p>{t("onedrive.intro.rclone")}</p>
      <p class="text-secondary">{t("onedrive.browser.readOnly")}</p>
      <div class="connect__actions">
        <button class="button button--primary" type="button" {@attach focus} onclick={() => void onedrive.start()}>
          {t("onedrive.intro.go")}
        </button>
        <button class="button" type="button" onclick={() => onedrive.cancel()}>{t("onedrive.cancel")}</button>
      </div>
    {:else if phase.name === "browser"}
      <p>{t("onedrive.browser.message")}</p>
      <p class="text-secondary">{t("onedrive.browser.rclone")}</p>
      <p class="text-secondary" aria-live="polite">{t("onedrive.browser.waiting")}</p>
      <div class="connect__actions">
        <button class="button" type="button" onclick={() => onedrive.reopen()}>{t("onedrive.browser.reopen")}</button>
        <button class="button" type="button" onclick={() => onedrive.cancel()}>{t("onedrive.cancel")}</button>
      </div>
    {:else if phase.name === "failed"}
      <p class="connect__error" role="alert">{phase.error}</p>
      <div class="connect__actions">
        <button class="button button--primary" type="button" onclick={() => void onedrive.start()}>
          {t("onedrive.retry")}
        </button>
        <button class="button" type="button" onclick={() => onedrive.cancel()}>{t("onedrive.close")}</button>
      </div>
    {/if}
  </section>
{/if}

<style>
  .connect {
    display: grid;
    gap: var(--space-3);
    padding: var(--space-4);
    border-radius: var(--radius-lg);
    background: var(--surface-raised);
    box-shadow: 0 0 0 var(--border-width) var(--separator);
  }

  .connect__actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .connect__error {
    color: var(--status-error);
  }
</style>
