<script lang="ts">
  // Step 5: the report. The numbers first, then per kind a list that opens
  // (problems first, open from the start), each with what to do. Saving
  // writes Markdown and CSV where the person chooses.
  import { onMount } from "svelte";
  import { i18n, t } from "$lib/i18n/index.svelte";
  import { formatFileSize, formatNumber } from "$lib/format";
  import { choice } from "$lib/choose.svelte";
  import { PROBLEMS, report, savedText } from "$lib/report.svelte";
  import { wizard } from "$lib/wizard.svelte";
  import { detectPlatform } from "$lib/platform";

  const canShare = detectPlatform() === "macos";

  const size = (bytes: number) => formatFileSize(bytes, i18n.locale);
  const count = (n: number) => formatNumber(n, i18n.locale, 0);
  const when = (seconds: number) =>
    new Intl.DateTimeFormat(i18n.locale, { dateStyle: "medium", timeStyle: "short" }).format(new Date(seconds * 1000));

  onMount(() => {
    const run = choice.plan?.id;
    if (run) void report.load(run);
  });

  const view = $derived(report.view);
  const problems = $derived(view ? view.groups.filter((g) => PROBLEMS.includes(g.status)).reduce((n, g) => n + g.count, 0) : 0);
</script>

<section class="report" aria-labelledby="report-title">
  <h1 id="report-title">{t("report.title")}</h1>

  {#if report.error}
    <p class="report__error" role="alert">{report.error}</p>
  {/if}

  {#if !choice.plan}
    <div class="card">
      <p>{t("report.noRun")}</p>
      <div class="report__save">
        <button class="button button--primary" type="button" onclick={() => wizard.go("places")}>{t("report.toPlaces")}</button>
      </div>
    </div>
  {:else if report.loading && !view}
    <progress aria-label={t("report.title")}></progress>
  {:else if view}
    <div class="card">
      <dl class="report__facts">
        <dt>{t("report.from")}</dt>
        <dd class="selectable">{view.from}</dd>
        <dt>{t("report.to")}</dt>
        <dd class="selectable">{view.to}</dd>
        {#if view.started}
          <dt>{t("report.time")}</dt>
          <dd>{when(view.started)}{#if view.finished} – {when(view.finished)}{/if}</dd>
        {/if}
        <dt>{t("report.check")}</dt>
        <dd>{t(`report.level.${view.level}`)}</dd>
      </dl>
      <p class={problems > 0 ? "report__big report__error" : "report__big"}>
        {problems > 0 ? t("report.problems", { count: count(problems) }) : t("report.allGood")}
      </p>
      {#if !view.checked}
        <p class="report__notice">{t("report.notChecked")}</p>
      {/if}
      <ul class="report__counts">
        {#each view.groups as group (group.status)}
          <li>{t(`report.status.${group.status}`)}: <strong>{count(group.count)}</strong></li>
        {/each}
      </ul>
    </div>

    {#each view.groups as group (group.status)}
      {#if group.items.length > 0}
        <details class="card" open={PROBLEMS.includes(group.status)}>
          <summary>
            <h2>{t(`report.status.${group.status}`)} ({count(group.count)})</h2>
          </summary>
          {#if PROBLEMS.includes(group.status) || group.status === "skipped"}
            <p class="text-secondary">{t(`report.hint.${group.status}`)}</p>
          {/if}
          <ul class="items">
            {#each group.items as line (line.source)}
              <li>
                <span class="selectable">{line.source}</span>
                {#if line.dest !== line.source}<span class="text-secondary"> → <span class="selectable">{line.dest}</span></span>{/if}
                {#if line.size > 0}<span class="text-secondary"> · {size(line.size)}</span>{/if}
                {#if line.reason}<div class="text-secondary selectable">{line.reason}</div>{/if}
                {#if line.advice}<div>{line.advice}</div>{/if}
              </li>
            {/each}
          </ul>
          {#if group.count > group.items.length}
            <p class="text-secondary">{t("report.more", { count: count(group.count - group.items.length) })}</p>
          {/if}
        </details>
      {/if}
    {/each}

    <div class="card">
      <p class="text-secondary">{t("report.saveText")}</p>
      <div class="report__save">
        <button class="button button--primary" type="button" onclick={() => void report.save()}>{t("report.save")}</button>
        {#if canShare}
          <button class="button" type="button" onclick={(event) => void report.share(event.currentTarget)}>{t("report.share")}</button>
        {/if}
        {#if report.saved}
          <button class="button" type="button" onclick={() => void report.reveal()}>{t("report.reveal")}</button>
        {/if}
      </div>
      <div aria-live="polite">
        {#if report.saved}
          <p>{savedText(report.saved)}</p>
        {/if}
      </div>
      <p class="text-secondary">{t(canShare ? "report.shareText" : "report.noSecrets")}</p>
    </div>
  {/if}

  {#if choice.plan}
    <div class="report__actions">
      <button class="button" type="button" onclick={() => wizard.go("copy")}>{t("wizard.back")}</button>
    </div>
  {/if}
</section>

<style>
  .report {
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

  summary {
    cursor: default;
  }

  summary h2 {
    display: inline;
    margin: 0;
    font-size: var(--font-size-lg);
  }

  .report__facts {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    gap: var(--space-1) var(--space-3);
    margin: 0;
  }

  .report__facts dt {
    color: var(--text-secondary);
  }

  .report__facts dd {
    margin: 0;
    overflow-wrap: anywhere;
  }

  .report__big {
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-semibold);
  }

  .report__counts,
  .items {
    display: grid;
    gap: var(--space-1);
    margin: 0;
    padding-inline-start: var(--space-4);
    overflow-wrap: anywhere;
  }

  .items {
    gap: var(--space-2);
  }

  .report__notice {
    color: var(--status-warning);
  }

  .report__error {
    color: var(--status-error);
  }

  .report__save {
    display: flex;
    gap: var(--space-2);
  }

  .report__actions {
    display: flex;
    justify-content: space-between;
    gap: var(--space-2);
  }
</style>
