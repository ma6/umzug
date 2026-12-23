<script lang="ts">
  // Step 2: what goes where. A source (location and folder) and a
  // destination; by default a new folder at the top of the destination,
  // so nothing gets mixed with what is there. Or straight into its top
  // level (1:1 on the same level), or a folder the person picks.
  import { onMount } from "svelte";
  import { t } from "$lib/i18n/index.svelte";
  import { places } from "$lib/accounts.svelte";
  import { choice } from "$lib/choose.svelte";
  import { wizard } from "$lib/wizard.svelte";
  import { preview } from "$lib/preview.svelte";
  import FolderPicker from "./FolderPicker.svelte";

  let picking = $state<"source" | "dest" | null>(null);

  const labelOf = (id: string) => places.list.find((p) => p.id === id)?.label ?? "";

  onMount(() => {
    void choice.prepare();
  });

  function folderText(folder: string): string {
    return folder ? folder.split("/").join(" › ") : t("choose.everything");
  }

  function sourceChanged() {
    choice.source = { ...choice.source, folder: "" };
    void choice.suggestName();
  }

  function destChanged() {
    choice.destFolder = "";
    void choice.suggestName();
  }

  async function next() {
    const plan = await choice.save();
    if (!plan) return;
    void preview.build(plan.id);
    wizard.go("preview");
  }
</script>

<section class="choose" aria-labelledby="choose-title">
  <h1 id="choose-title">{t("choose.title")}</h1>
  <p class="text-secondary">{t("choose.intro")}</p>

  <fieldset class="side">
    <legend><h2>{t("choose.from")}</h2></legend>
    <div class="field">
      <label class="field__label" for="choose-source">{t("choose.place")}</label>
      <select id="choose-source" bind:value={choice.source.account} onchange={sourceChanged}>
        {#each places.list as place (place.id)}
          <option value={place.id}>{place.label}</option>
        {/each}
      </select>
    </div>
    <div class="side__folder">
      <span><span class="field__label">{t("choose.folder")}:</span> <span class="selectable">{folderText(choice.source.folder)}</span></span>
      <button class="button" type="button" disabled={!choice.source.account} onclick={() => (picking = "source")}>
        {t("choose.chooseFolder")}
      </button>
    </div>
    {#if picking === "source"}
      <FolderPicker
        account={choice.source.account}
        place={labelOf(choice.source.account)}
        start={choice.source.folder}
        onchoose={(folder) => {
          choice.source = { ...choice.source, folder };
          picking = null;
        }}
        oncancel={() => (picking = null)}
      />
    {/if}
  </fieldset>

  <fieldset class="side">
    <legend><h2>{t("choose.to")}</h2></legend>
    <div class="field">
      <label class="field__label" for="choose-dest">{t("choose.place")}</label>
      <select id="choose-dest" bind:value={choice.destAccount} onchange={destChanged}>
        {#each places.list as place (place.id)}
          <option value={place.id}>{place.label}</option>
        {/each}
      </select>
    </div>
    <div class="options" role="radiogroup" aria-label={t("choose.folder")}>
      <label class="option">
        <input type="radio" name="dest-kind" value="new" bind:group={choice.destKind} />
        <span>
          {t("choose.newFolder", { name: choice.newName })}
          <span class="field__hint">{t("choose.newFolderHint")}</span>
        </span>
      </label>
      <label class="option">
        <input type="radio" name="dest-kind" value="top" bind:group={choice.destKind} />
        <span>
          {t("choose.topLevel", { name: labelOf(choice.destAccount) })}
          <span class="field__hint">{t("choose.topLevelHint")}</span>
        </span>
      </label>
      <label class="option">
        <input type="radio" name="dest-kind" value="own" bind:group={choice.destKind} />
        <span>{t("choose.ownFolder")}{#if choice.destKind === "own" && choice.destFolder}: <span class="selectable">{folderText(choice.destFolder)}</span>{/if}</span>
      </label>
    </div>
    {#if choice.destKind === "own"}
      <div>
        <button class="button" type="button" disabled={!choice.destAccount} onclick={() => (picking = "dest")}>
          {t("choose.otherFolder")}
        </button>
      </div>
    {/if}
    {#if picking === "dest"}
      <FolderPicker
        account={choice.destAccount}
        place={labelOf(choice.destAccount)}
        start={choice.destFolder}
        onchoose={(folder) => {
          choice.destFolder = folder;
          // The top level has its own choice.
          choice.destKind = folder ? "own" : "top";
          picking = null;
        }}
        oncancel={() => (picking = null)}
      />
    {/if}
  </fieldset>

  {#if choice.error}
    <p class="choose__error" role="alert">{choice.error}</p>
  {/if}

  <div class="choose__actions">
    <button class="button" type="button" onclick={() => wizard.go("places")}>{t("wizard.back")}</button>
    <button
      class="button button--primary"
      type="button"
      disabled={choice.busy || !choice.source.account || !choice.destAccount || (choice.destKind === "own" && !choice.destFolder)}
      onclick={() => void next()}
    >
      {t("wizard.next")}
    </button>
  </div>
</section>

<style>
  .choose {
    display: grid;
    gap: var(--space-4);
    max-width: var(--measure);
  }

  .side {
    display: grid;
    gap: var(--space-3);
    padding: var(--space-4);
    border-radius: var(--radius-lg);
    background: var(--surface-raised);
    box-shadow: 0 0 0 var(--border-width) var(--separator);
  }

  .side legend h2 {
    margin: 0;
  }

  .side__folder {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .options {
    display: grid;
    gap: var(--space-2);
  }

  .option {
    display: flex;
    align-items: baseline;
    gap: var(--space-2);
  }

  .option > span {
    display: grid;
    gap: var(--space-1);
  }

  .choose__actions {
    display: flex;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .choose__error {
    color: var(--status-error);
  }
</style>
