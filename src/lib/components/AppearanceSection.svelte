<script lang="ts">
  // Settings › Appearance: colour scheme and interface language.
  import { systemLocale, t } from "$lib/i18n/index.svelte";
  import { COLOUR_SCHEMES, setSetting, settings, UI_LANGUAGES, type UiLanguage } from "$lib/settings.svelte";
</script>

<section class="pane" aria-labelledby="appearance-title">
  <h2 id="appearance-title">{t("appearance.title")}</h2>
  <p class="text-secondary">{t("appearance.intro")}</p>

  <ul class="rows">
    <li class="row">
      <div class="row__text">
        <span class="row__label" id="scheme-label">{t("appearance.colourScheme.label")}</span>
        <p id="scheme-hint" class="row__hint">{t("appearance.colourScheme.hint")}</p>
      </div>
      <div class="segmented" role="radiogroup" aria-labelledby="scheme-label" aria-describedby="scheme-hint">
        {#each COLOUR_SCHEMES as scheme (scheme)}
          <label>
            <input
              type="radio"
              name="colour-scheme"
              value={scheme}
              checked={settings.colourScheme === scheme}
              onchange={() => setSetting("colourScheme", scheme)}
            />
            {t(`appearance.colourScheme.${scheme}`)}
          </label>
        {/each}
      </div>
    </li>

    <li class="row">
      <div class="row__text">
        <label class="row__label" for="ui-language">{t("appearance.language.label")}</label>
        <p id="language-hint" class="row__hint">{t("appearance.language.hint")}</p>
      </div>
      <select
        id="ui-language"
        value={settings.uiLanguage}
        aria-describedby="language-hint"
        onchange={(e) => setSetting("uiLanguage", e.currentTarget.value as UiLanguage)}
      >
        {#each UI_LANGUAGES as language (language)}
          {#if language === "system"}
            <option value="system">
              {t("appearance.language.system", { language: t(`appearance.language.${systemLocale()}`) })}
            </option>
          {:else}
            <option value={language} lang={language}>{t(`appearance.language.${language}`)}</option>
          {/if}
        {/each}
      </select>
    </li>
  </ul>

  </section>

<style>
  /* Next to a label with a hint, the menu keeps its own width. */
  .row > select {
    flex: none;
    min-width: 12rem;
  }
</style>
