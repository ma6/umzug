<script lang="ts">
  // Step 3: what will happen. Counts and space first, then each kind of
  // problem with its choice; the safe choice is preselected. Nothing is
  // copied before "Start Copying".
  import { onMount } from "svelte";
  import { i18n, t } from "$lib/i18n/index.svelte";
  import { formatFileSize, formatNumber } from "$lib/format";
  import { choice } from "$lib/choose.svelte";
  import { groupCount, LEVELS, newName, preview, type Group } from "$lib/preview.svelte";
  import { wizard } from "$lib/wizard.svelte";

  const SHOWN = 20;
  const size = (bytes: number) => formatFileSize(bytes, i18n.locale);
  const count = (n: number) => formatNumber(n, i18n.locale, 0);

  onMount(() => {
    if (choice.plan && preview.run !== choice.plan.id) void preview.build(choice.plan.id);
  });

  const view = $derived(preview.view);
  const job = $derived(preview.job);
  const blocked = $derived(!view || !job || !job.fits || (job.bytes === 0 && job.renamed === 0 && view.newFiles === 0));

  const CHOICES: Partial<Record<Group, { options: string[] }>> = {
    existing: { options: ["skip", "overwrite"] },
    forbidden: { options: ["replace", "underscore", "skip"] },
    reserved: { options: ["underscore", "skip"] },
    shortcut: { options: ["copy", "skip"] },
  };

  function valueOf(group: Group): string {
    if (group === "existing") return preview.decisions.overwrite ? "overwrite" : "skip";
    if (group === "forbidden") return preview.decisions.forbidden;
    if (group === "shortcut") return preview.decisions.shortcuts ? "copy" : "skip";
    return preview.decisions.reserved;
  }

  function choose(group: Group, option: string) {
    if (group === "existing") preview.decisions = { ...preview.decisions, overwrite: option === "overwrite" };
    else if (group === "forbidden") preview.decisions = { ...preview.decisions, forbidden: option as "replace" | "underscore" | "skip" };
    else if (group === "reserved") preview.decisions = { ...preview.decisions, reserved: option as "underscore" | "skip" };
    else if (group === "shortcut") preview.decisions = { ...preview.decisions, shortcuts: option === "copy" };
    void preview.decide();
  }

  async function start() {
    if (await preview.confirm()) wizard.go("copy");
  }
</script>

<section class="preview" aria-labelledby="preview-title" aria-busy={preview.loading}>
  <h1 id="preview-title">{t("preview.title")}</h1>
  <p class="text-secondary">{t("preview.intro")}</p>

  {#if preview.loading}
    <div class="card" aria-live="polite">
      <p>{t("preview.loading")}</p>
      <p class="text-secondary">{t("preview.loadingHint")}</p>
      <progress aria-label={t("preview.loading")}></progress>
    </div>
  {:else if preview.error}
    <p class="preview__error" role="alert">{preview.error}</p>
  {:else if view && job}
    <div class="card">
      <p class="preview__big">{t("preview.files", { count: count(view.files), size: size(view.bytes) })}</p>
      {#if view.doneFiles > 0}<p>{t("preview.done", { count: count(view.doneFiles) })}</p>{/if}
      <p>{t("preview.copy", { size: size(job.bytes) })}</p>
      {#if view.free !== null}
        <p class="text-secondary">{t("preview.free", { size: size(view.free) })}</p>
      {:else}
        <p class="text-secondary">{t("preview.freeUnknown")}</p>
      {/if}
      {#if !job.fits && view.free !== null}
        <p class="preview__error" role="alert">{t("preview.noSpace", { need: size(job.bytes), free: size(view.free) })}</p>
      {/if}
      {#if view.files > 0 && view.files === view.doneFiles}
        <p>{t("preview.nothing")}</p>
      {:else if view.groups.length === 0}
        <p>{t("preview.allGood")}</p>
      {/if}
    </div>

    {#each view.groups as group (group.group)}
      <section class="card group" aria-labelledby={`group-${group.group}`}>
        <h2 id={`group-${group.group}`}>{t(`preview.group.${group.group}.title`, { count: count(groupCount(group)) })}</h2>
        <p class="text-secondary">{t(`preview.group.${group.group}.text`)}</p>
        {#if CHOICES[group.group]}
          <fieldset>
            <legend class="visually-hidden">{t(`preview.group.${group.group}.title`, { count: count(groupCount(group)) })}</legend>
            {#each CHOICES[group.group]?.options ?? [] as option, index (option)}
              <label class="option">
                <input
                  type="radio"
                  name={`decision-${group.group}`}
                  value={option}
                  checked={valueOf(group.group) === option}
                  onchange={() => choose(group.group, option)}
                />
                <span>
                  {t(`preview.group.${group.group}.${option}`)}{#if index === 0} <span class="text-secondary">({t("preview.recommended")})</span>{/if}
                </span>
              </label>
            {/each}
          </fieldset>
        {/if}
        <details>
          <summary>{t("preview.showItems")}</summary>
          <ul class="items">
            {#each group.items.slice(0, SHOWN) as item (item.path)}
              <li>
                <span class="selectable">{item.path}</span>
                {#if item.files > 1}<span class="text-secondary"> · {t("preview.folderFiles", { count: count(item.files) })}</span>{/if}
                {#if newName(item, group.group, preview.decisions)}
                  <span class="text-secondary"> {t("preview.becomes")} </span><span class="selectable">{newName(item, group.group, preview.decisions)}</span>
                {/if}
              </li>
            {/each}
          </ul>
          {#if group.items.length > SHOWN}
            <p class="text-secondary">{t("preview.more", { count: count(group.items.length - SHOWN) })}</p>
          {/if}
        </details>
      </section>
    {/each}

    {#if view.onedrive}
      <section class="card group" aria-labelledby="onedrive-title">
        <h2 id="onedrive-title">{t("preview.onedrive.title")}</h2>
        <p class="text-secondary">{t("preview.onedrive.shared")}</p>
      </section>
    {/if}

    <section class="card group" aria-labelledby="verify-title">
      <h2 id="verify-title">{t("preview.verify.title")}</h2>
      <p class="text-secondary">{t("preview.verify.text")}</p>
      <fieldset>
        <legend class="visually-hidden">{t("preview.verify.title")}</legend>
        {#each LEVELS as level, index (level)}
          <label class="option">
            <input
              type="radio"
              name="verify"
              value={level}
              checked={preview.decisions.verify === level}
              onchange={() => (preview.decisions = { ...preview.decisions, verify: level })}
            />
            <span>
              {t(`preview.verify.${level}`)}{#if index === 0} <span class="text-secondary">({t("preview.recommended")})</span>{/if}
            </span>
          </label>
        {/each}
      </fieldset>
    </section>
  {/if}

  <div class="preview__actions">
    <button class="button" type="button" onclick={() => wizard.go("choose")}>{t("wizard.back")}</button>
    <span class="preview__end">
      {#if preview.error && choice.plan}
        <button class="button" type="button" onclick={() => choice.plan && void preview.build(choice.plan.id)}>{t("preview.again")}</button>
      {/if}
      <button class="button button--primary" type="button" disabled={blocked || preview.busy} onclick={() => void start()}>
        {t("preview.start")}
      </button>
    </span>
  </div>
</section>

<style>
  .preview {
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

  .preview__big {
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-semibold);
  }

  .option {
    display: flex;
    align-items: baseline;
    gap: var(--space-2);
    padding: var(--space-1) 0;
  }

  .items {
    display: grid;
    gap: var(--space-1);
    margin: var(--space-2) 0 0;
    padding-inline-start: var(--space-4);
    overflow-wrap: anywhere;
  }

  .preview__actions {
    display: flex;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .preview__end {
    display: flex;
    gap: var(--space-2);
  }

  .preview__error {
    color: var(--status-error);
  }
</style>
