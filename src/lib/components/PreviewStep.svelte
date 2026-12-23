<script lang="ts">
  // Step 3: the preview (#9).
  import { t } from "$lib/i18n/index.svelte";
  import { wizard } from "$lib/wizard.svelte";
</script>

<section class="preview" aria-labelledby="preview-title">
  <h1 id="preview-title">{t("preview.title")}</h1>
  <p class="text-secondary">{t("preview.intro")}</p>
  <div><button class="button" type="button" onclick={() => wizard.go("choose")}>{t("wizard.back")}</button></div>
</section>

<style>
  .preview {
    display: grid;
    gap: var(--space-4);
    max-width: var(--measure);
  }
</style>
