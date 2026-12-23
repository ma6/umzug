<script lang="ts">
  // The offer to go on with a move that stopped before its end.
  import { i18n, t } from "$lib/i18n/index.svelte";
  import { formatFileSize } from "$lib/format";
  import { resume } from "$lib/resume.svelte";

  const size = (bytes: number) => formatFileSize(bytes, i18n.locale);
</script>

{#if resume.offered}
  {@render card(resume.offered)}
{/if}

{#snippet card(item: NonNullable<typeof resume.offered>)}
  <section class="resume" aria-labelledby="resume-title">
    <h2 id="resume-title">{t("resume.title")}</h2>
    <p>{resume.text(item)}</p>
    {#if item.totalBytes > 0 && item.stage !== "verifying"}
      <p class="text-secondary">{t("resume.copied", { bytes: size(item.copiedBytes), total: size(item.totalBytes) })}</p>
    {:else if item.stage === "verifying"}
      <p class="text-secondary">{t("resume.verifying")}</p>
    {/if}
    <p class="text-secondary">{t("resume.nothingTwice")}</p>
    <div class="resume__actions">
      <button class="button" type="button" onclick={() => resume.later()}>{t("resume.later")}</button>
      <button class="button button--primary" type="button" onclick={() => resume.goOn()}>{t("resume.goOn")}</button>
    </div>
  </section>
{/snippet}

<style>
  .resume {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-4);
    border-radius: var(--radius-lg);
    background: var(--surface-raised);
    box-shadow: 0 0 0 var(--border-width) var(--separator);
  }

  .resume h2 {
    margin: 0;
  }

  .resume__actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
  }
</style>
