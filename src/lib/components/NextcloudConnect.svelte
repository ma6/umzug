<script lang="ts">
  // Connecting a Nextcloud in three steps, in the main window: address,
  // warning for http at home, sign in in the browser.
  import { t } from "$lib/i18n/index.svelte";
  import { connect } from "$lib/nextcloud.svelte";

  const phase = $derived(connect.phase);
  let field = $state<HTMLInputElement | null>(null);

  $effect(() => {
    if (phase.name === "address" && !phase.busy) field?.focus();
  });

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (connect.address.trim()) void connect.check();
  }
</script>

{#if phase.name !== "idle"}
  <section class="connect" aria-labelledby="connect-title">
    {#if phase.name === "address"}
      <h2 id="connect-title">{t("nextcloud.title")}</h2>
      <p class="text-secondary">{t("nextcloud.intro")}</p>
      <form class="connect__form" onsubmit={submit}>
        <div class="field">
          <label class="field__label" for="nextcloud-address">{t("nextcloud.addressLabel")}</label>
          <input
            id="nextcloud-address"
            type="text"
            inputmode="url"
            autocomplete="url"
            autocapitalize="off"
            spellcheck="false"
            placeholder="cloud.example.org"
            aria-describedby="nextcloud-address-hint"
            aria-invalid={phase.error ? "true" : undefined}
            disabled={phase.busy}
            bind:this={field}
            bind:value={connect.address}
          />
          <span id="nextcloud-address-hint" class="field__hint">{t("nextcloud.addressHint")}</span>
        </div>
        {#if phase.error}
          <p class="connect__error" role="alert">{phase.error}</p>
        {/if}
        {#if phase.busy}
          <p class="text-secondary" aria-live="polite">{t("nextcloud.checking")}</p>
        {/if}
        <div class="connect__actions">
          <button class="button button--primary" type="submit" disabled={phase.busy || !connect.address.trim()}>
            {t("nextcloud.next")}
          </button>
          <button class="button" type="button" onclick={() => connect.cancel()}>{t("nextcloud.cancel")}</button>
        </div>
      </form>
    {:else if phase.name === "insecure"}
      <h2 id="connect-title">{t("nextcloud.insecure.title")}</h2>
      <p class="connect__warning">{t("nextcloud.insecure.message")}</p>
      <p class="text-secondary selectable">{phase.address.base}</p>
      <div class="connect__actions">
        <button class="button" type="button" onclick={() => void connect.signIn(phase.address)}>
          {t("nextcloud.insecure.ok")}
        </button>
        <button class="button button--primary" type="button" onclick={() => connect.cancel()}>
          {t("nextcloud.cancel")}
        </button>
      </div>
    {:else if phase.name === "browser"}
      <h2 id="connect-title">{t("nextcloud.browser.title")}</h2>
      <p>{t("nextcloud.browser.message")}</p>
      <p class="text-secondary" aria-live="polite">{t("nextcloud.browser.waiting")}</p>
      <div class="connect__actions">
        <button class="button" type="button" onclick={() => connect.reopen()}>{t("nextcloud.browser.reopen")}</button>
        <button class="button" type="button" onclick={() => connect.cancel()}>{t("nextcloud.cancel")}</button>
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

  .connect__form {
    display: grid;
    gap: var(--space-3);
  }

  .connect__actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .connect__error {
    color: var(--status-error);
  }

  .connect__warning {
    color: var(--status-warning);
  }
</style>
