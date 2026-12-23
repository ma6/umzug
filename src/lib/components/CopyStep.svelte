<script lang="ts">
  // Step 4: copying. Starts the confirmed run, shows how far it is and
  // offers pause and go on. What is copied is never copied again.
  import { onMount } from "svelte";
  import { i18n, t } from "$lib/i18n/index.svelte";
  import { formatFileSize, formatNumber, formatPercent } from "$lib/format";
  import { choice } from "$lib/choose.svelte";
  import { copying, problems, share, timeLeft, verifiedText } from "$lib/copy.svelte";
  import { wizard } from "$lib/wizard.svelte";

  const SHOWN = 20;
  const size = (bytes: number) => formatFileSize(bytes, i18n.locale);
  const count = (n: number) => formatNumber(n, i18n.locale, 0);

  onMount(() => {
    void copying.attach().then(() => {
      const run = choice.plan?.id;
      if (run && copying.run !== run && copying.status !== "copying") void copying.start(run);
    });
  });

  const progress = $derived(copying.progress);
  const running = $derived(copying.status === "copying");
</script>

<section class="copy" aria-labelledby="copy-title">
  <h1 id="copy-title">{t("copy.title")}</h1>
  <p class="text-secondary">{t("copy.intro")}</p>

  {#if copying.error}
    <p class="copy__error" role="alert">{copying.error}</p>
  {/if}

  {#if progress || running || copying.status === "done"}
    <div class="card">
      {#if progress}
        <progress max="1" value={share(progress)} aria-label={t("copy.title")} aria-valuetext={formatPercent(share(progress), i18n.locale)}></progress>
        <p class="copy__big">{formatPercent(share(progress), i18n.locale)}</p>
        {#if progress.phase === "verifying"}
          <p>{t("copy.verifying")}</p>
          {#if progress.totalFiles > 0}
            <p class="text-secondary">{t("copy.reading", { count: count(progress.files), total: count(progress.totalFiles) })}</p>
          {/if}
        {:else}
          <p>
            {t("copy.files", { count: count(progress.files), total: count(progress.totalFiles) })} ·
            {t("copy.bytes", { bytes: size(progress.bytes), total: size(progress.totalBytes) })}
          </p>
        {/if}
        {#if running && progress.phase !== "waiting" && progress.phase !== "verifying"}
          <p class="text-secondary">
            {#if progress.speed > 0}{t("copy.speed", { speed: size(progress.speed) })}{/if}
            {#if progress.eta !== null} · {t("copy.eta", { time: timeLeft(progress.eta) })}{/if}
          </p>
        {/if}
      {:else if running}
        <progress aria-label={t("copy.title")}></progress>
      {/if}

      <div aria-live="polite">
        {#if running && progress?.phase === "waiting"}
          <p class="copy__notice">{t("copy.waiting", { seconds: count(progress.retryIn ?? 0) })}</p>
        {:else if running && progress?.slow}
          <p class="copy__notice">{t("copy.slow")}</p>
        {:else if running && progress?.phase === "renaming"}
          <p>{t("copy.renaming")}</p>
        {/if}
        {#if copying.status === "paused"}
          <p>{t("copy.paused")}</p>
        {:else if copying.status === "done"}
          <p class="copy__big">{copying.failures.length > 0 ? t("copy.doneFailed", { count: count(copying.failures.length) }) : t("copy.done")}</p>
          {#if copying.verified}
            <p class={problems(copying.verified) > 0 ? "copy__error" : ""}>{verifiedText(copying.verified)}</p>
          {/if}
          {#if copying.reportInDest}
            <p>{t("copy.reportInDest", { name: copying.reportInDest })}</p>
          {:else if copying.reportInDest === false}
            <p class="copy__notice">{t("copy.reportInDestFailed")}</p>
          {/if}
        {/if}
      </div>
      {#if running}
        <p class="text-secondary">{t("copy.awake")}</p>
      {/if}
    </div>
  {/if}

  {#if copying.status === "done" && copying.failures.length > 0}
    <section class="card" aria-labelledby="copy-failed">
      <h2 id="copy-failed">{t("copy.failedTitle", { count: count(copying.failures.length) })}</h2>
      <p class="text-secondary">{t("copy.failedText")}</p>
      <ul class="items">
        {#each copying.failures.slice(0, SHOWN) as failure (failure.path)}
          <li class="selectable">{failure.path}</li>
        {/each}
      </ul>
      {#if copying.failures.length > SHOWN}
        <p class="text-secondary">{t("preview.more", { count: count(copying.failures.length - SHOWN) })}</p>
      {/if}
    </section>
  {/if}

  <div class="copy__actions">
    <button class="button" type="button" disabled={running} onclick={() => wizard.go("preview")}>{t("wizard.back")}</button>
    {#if running}
      <button class="button" type="button" onclick={() => void copying.pause()}>{t("copy.pause")}</button>
    {:else if copying.status === "done"}
      <button class="button button--primary" type="button" onclick={() => wizard.go("report")}>{t("copy.toReport")}</button>
    {:else if choice.plan}
      <span class="copy__end">
        {#if copying.error}
          <button class="button" type="button" onclick={() => wizard.go("report")}>{t("copy.toReport")}</button>
        {/if}
        <button class="button button--primary" type="button" onclick={() => choice.plan && void copying.start(choice.plan.id)}>
          {t("copy.resume")}
        </button>
      </span>
    {/if}
  </div>
</section>

<style>
  .copy {
    display: grid;
    gap: var(--space-4);
    max-width: var(--measure);
  }

  .card {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-4);
    border-radius: var(--radius-lg);
    background: var(--surface-raised);
    box-shadow: 0 0 0 var(--border-width) var(--separator);
  }

  .card h2 {
    margin: 0;
  }

  progress {
    width: 100%;
  }

  .copy__big {
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-semibold);
  }

  .copy__notice {
    color: var(--status-warning);
  }

  .items {
    display: grid;
    gap: var(--space-1);
    margin: 0;
    padding-inline-start: var(--space-4);
    overflow-wrap: anywhere;
  }

  .copy__actions {
    display: flex;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .copy__end {
    display: flex;
    gap: var(--space-2);
  }

  .copy__error {
    color: var(--status-error);
  }
</style>
