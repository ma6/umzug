<script lang="ts">
  // Browsing the folders of one location to choose one. Only reads.
  import { onMount, untrack } from "svelte";
  import { t } from "$lib/i18n/index.svelte";
  import { FolderBrowser } from "$lib/choose.svelte";

  type Props = { account: string; place: string; start?: string; onchoose: (folder: string) => void; oncancel: () => void };
  const { account, place, start = "", onchoose, oncancel }: Props = $props();

  // The picker opens anew for each choice; it starts where the choice is.
  const browser = untrack(() => new FolderBrowser(account, start));
  let heading = $state<HTMLHeadingElement | null>(null);

  onMount(() => {
    heading?.focus();
    void browser.load();
  });
</script>

<section class="picker" aria-labelledby="picker-title">
  <h3 id="picker-title" tabindex="-1" bind:this={heading}>{t("picker.title", { place })}</h3>

  <nav aria-label={t("picker.path")}>
    <ol class="picker__path">
      <li>
        {#if browser.parts.length === 0}
          <span aria-current="location">{t("picker.top")}</span>
        {:else}
          <button class="picker__link" type="button" onclick={() => void browser.goTo(0)}>{t("picker.top")}</button>
        {/if}
      </li>
      {#each browser.parts as part, index (index)}
        <li>
          {#if index === browser.parts.length - 1}
            <span aria-current="location">{part}</span>
          {:else}
            <button class="picker__link" type="button" onclick={() => void browser.goTo(index + 1)}>{part}</button>
          {/if}
        </li>
      {/each}
    </ol>
  </nav>

  {#if browser.loading}
    <p class="text-secondary" aria-live="polite">{t("picker.loading")}</p>
  {:else if browser.error}
    <p class="picker__error" role="alert">{browser.error}</p>
    <div><button class="button" type="button" onclick={() => void browser.load()}>{t("picker.retry")}</button></div>
  {:else if browser.entries.length === 0}
    <p class="text-secondary">{t("picker.empty")}</p>
  {:else}
    <ul class="picker__list">
      {#each browser.entries as name (name)}
        <li>
          <button class="picker__entry" type="button" aria-label={t("picker.open", { name })} onclick={() => void browser.open(name)}>
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d="M3 6.5A1.5 1.5 0 0 1 4.5 5h4.6l2 2h8.4A1.5 1.5 0 0 1 21 8.5v9a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z" />
            </svg>
            <span>{name}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}

  <div class="picker__actions">
    <button class="button button--primary" type="button" disabled={browser.loading || !!browser.error} onclick={() => onchoose(browser.folder)}>
      {t("picker.choose")}
    </button>
    <button class="button" type="button" onclick={oncancel}>{t("picker.cancel")}</button>
  </div>
</section>

<style>
  .picker {
    display: grid;
    gap: var(--space-3);
    padding: var(--space-4);
    border-radius: var(--radius-lg);
    background: var(--surface-sunken);
  }

  .picker h3:focus {
    outline: none;
  }

  .picker__path {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1);
    margin: 0;
    padding: 0;
    list-style: none;
    font-size: var(--font-size-sm);
  }

  .picker__path li + li::before {
    content: "›";
    margin-inline-end: var(--space-1);
    color: var(--text-secondary);
  }

  .picker__link {
    padding: 0;
    font: inherit;
    color: var(--accent-ink);
    background: none;
    border: 0;
    text-decoration: underline;
  }

  .picker__list {
    display: grid;
    max-height: 16rem;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
    border-radius: var(--radius);
    background: var(--surface-raised);
    box-shadow: 0 0 0 var(--border-width) var(--separator);
  }

  .picker__entry {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    padding: var(--space-2) var(--space-3);
    font: inherit;
    color: var(--text);
    text-align: start;
    background: none;
    border: 0;
    overflow-wrap: anywhere;
  }

  .picker__entry:hover {
    background: var(--selection);
  }

  li + li > .picker__entry {
    border-top: var(--border-width) solid var(--separator);
  }

  .picker__entry svg {
    flex: none;
    width: 20px;
    height: 20px;
    fill: var(--accent-ink);
  }

  .picker__actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .picker__error {
    color: var(--status-error);
  }
</style>
