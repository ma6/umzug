<script lang="ts">
  // The steps of a move in the sidebar. Earlier steps can be opened again;
  // later ones open only through the main area.
  import { t } from "$lib/i18n/index.svelte";
  import { STEPS, wizard } from "$lib/wizard.svelte";
</script>

<ol class="steps" aria-label={t("steps.label")}>
  {#each STEPS as step, index (step)}
    {@const current = wizard.step === step}
    <li>
      <button
        class={["step", current && "step--current"]}
        type="button"
        disabled={!wizard.reachable(step) || current}
        aria-current={current ? "step" : undefined}
        onclick={() => wizard.go(step)}
      >
        <span class="step__number" aria-hidden="true">{index + 1}</span>
        <span>{t(`steps.${step}`)}</span>
        {#if current}<span class="visually-hidden">({t("steps.current")})</span>{/if}
      </button>
    </li>
  {/each}
</ol>
{#if wizard.locked && wizard.step !== "places"}
  <p class="steps__locked">{t("steps.locked")}</p>
{/if}

<style>
  .steps {
    display: grid;
    gap: var(--space-1);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .steps__locked {
    margin: var(--space-2) 0 0;
    padding-inline: var(--space-2);
    font-size: var(--font-size-sm);
    color: var(--text-secondary);
  }

  .step {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    padding: var(--space-2);
    font: inherit;
    color: var(--text);
    text-align: start;
    background: none;
    border: 0;
    border-radius: var(--radius);
  }

  .step:disabled {
    color: var(--text-secondary);
  }

  .step:not(:disabled):hover {
    background: var(--selection);
  }

  .step--current,
  .step--current:disabled {
    color: var(--text);
    font-weight: var(--font-weight-semibold);
    background: var(--selection);
  }

  .step__number {
    display: inline-grid;
    place-items: center;
    width: 1.5em;
    height: 1.5em;
    font-size: var(--font-size-sm);
    border-radius: 50%;
    box-shadow: 0 0 0 var(--border-width) currentColor;
  }

  .step--current .step__number {
    color: var(--accent-text);
    background: var(--accent);
    box-shadow: none;
  }
</style>
