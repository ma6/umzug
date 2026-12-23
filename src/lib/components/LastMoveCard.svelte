<script lang="ts">
  // The last move at start: go on with one that stopped before its end, or
  // look at the report of one that is done.
  import { i18n, t } from "$lib/i18n/index.svelte";
  import { formatFileSize, formatNumber } from "$lib/format";
  import { lastMove } from "$lib/lastmove.svelte";

  const size = (bytes: number) => formatFileSize(bytes, i18n.locale);
  const count = (n: number) => formatNumber(n, i18n.locale, 0);
</script>

{#if lastMove.shown}
  {@render card(lastMove.shown)}
{/if}

{#snippet card(item: NonNullable<typeof lastMove.shown>)}
  {@const done = item.stage === "done"}
  <section class="last" aria-labelledby="last-title">
    <h2 id="last-title">{t(done ? "lastMove.doneTitle" : "lastMove.title")}</h2>
    <p>{lastMove.text(item)}</p>
    {#if done}
      <p class={item.problems > 0 ? "last__problems" : "text-secondary"}>
        {item.problems > 0 ? t("lastMove.problems", { count: count(item.problems) }) : t("report.allGood")}
      </p>
    {:else}
      {#if item.stage === "verifying"}
        <p class="text-secondary">{t("lastMove.verifying")}</p>
      {:else if item.totalBytes > 0}
        <p class="text-secondary">{t("lastMove.copied", { bytes: size(item.copiedBytes), total: size(item.totalBytes) })}</p>
      {/if}
      <p class="text-secondary">{t("lastMove.nothingTwice")}</p>
    {/if}
    <div class="last__actions">
      {#if done}
        <button class="button" type="button" onclick={() => lastMove.hide()}>{t("lastMove.newMove")}</button>
        <button class="button button--primary" type="button" onclick={() => lastMove.showReport()}>{t("lastMove.showReport")}</button>
      {:else}
        <button class="button" type="button" onclick={() => lastMove.hide()}>{t("lastMove.later")}</button>
        <button class="button button--primary" type="button" onclick={() => lastMove.goOn()}>{t("lastMove.goOn")}</button>
      {/if}
    </div>
  </section>
{/snippet}

<style>
  .last {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-4);
    border-radius: var(--radius-lg);
    background: var(--surface-raised);
    box-shadow: 0 0 0 var(--border-width) var(--separator);
  }

  .last h2 {
    margin: 0;
  }

  .last__problems {
    color: var(--status-error);
  }

  .last__actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
  }
</style>
