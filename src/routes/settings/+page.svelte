<script lang="ts">
  // Settings window: sections on the left, the chosen one on the right.
  import { onMount } from "svelte";
  import { isTauri } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { t } from "$lib/i18n/index.svelte";
  import "$lib/styles/settings.css";
  import AppearanceSection from "$lib/components/AppearanceSection.svelte";
  import UpdatesSection from "$lib/components/UpdatesSection.svelte";

  const SECTIONS = [
    { id: "appearance", label: "appearance.title" },
    { id: "updates", label: "update.title" },
  ] as const;
  // Keep in step with SETTINGS_SECTIONS in src-tauri/src/lib.rs.
  type SectionId = (typeof SECTIONS)[number]["id"];

  const isSection = (value: unknown): value is SectionId => SECTIONS.some((s) => s.id === value);

  let active = $state<SectionId>(
    (() => {
      const wanted = new URLSearchParams(location.search).get("section");
      return isSection(wanted) ? wanted : "appearance";
    })(),
  );
  const tabs: Record<string, HTMLButtonElement> = $state({});

  onMount(() => {
    if (!isTauri()) return;
    // Opened again for a section while the window is open.
    const stop = listen<string>("settings://section", (event) => {
      if (isSection(event.payload)) active = event.payload;
    });
    return () => void stop.then((f) => f());
  });

  $effect(() => {
    const title = t("settings.title");
    if (isTauri()) void getCurrentWindow().setTitle(title);
    document.title = title;
  });

  function select(id: SectionId, focus = false) {
    active = id;
    if (focus) tabs[id]?.focus();
  }

  /** Arrow keys, Home and End move between the sections (ARIA tabs). */
  function onkeydown(event: KeyboardEvent) {
    const index = SECTIONS.findIndex((s) => s.id === active);
    const last = SECTIONS.length - 1;
    const next =
      event.key === "ArrowDown"
        ? Math.min(index + 1, last)
        : event.key === "ArrowUp"
          ? Math.max(index - 1, 0)
          : event.key === "Home"
            ? 0
            : event.key === "End"
              ? last
              : null;
    if (next === null) return;
    event.preventDefault();
    select(SECTIONS[next].id, true);
  }
</script>

<div class="settings">
  <h1 class="visually-hidden">{t("settings.title")}</h1>
  <nav class="sections">
    <div role="tablist" aria-orientation="vertical" aria-label={t("settings.sections.label")}>
      {#each SECTIONS as section (section.id)}
        <button
          bind:this={tabs[section.id]}
          id="tab-{section.id}"
          class={["section", { "section--active": active === section.id }]}
          type="button"
          role="tab"
          aria-selected={active === section.id}
          aria-controls="panel-{section.id}"
          tabindex={active === section.id ? 0 : -1}
          onclick={() => select(section.id)}
          {onkeydown}
        >
          {t(section.label)}
        </button>
      {/each}
    </div>
  </nav>

  <main class="panel">
    <div id="panel-{active}" role="tabpanel" aria-labelledby="tab-{active}">
      {#if active === "appearance"}
        <AppearanceSection />
      {:else}
        <UpdatesSection />
      {/if}
    </div>
  </main>
</div>

<style>
  .settings {
    display: grid;
    grid-template-columns: 11rem minmax(0, 1fr);
    height: 100vh;
    background: var(--window);
  }

  .sections {
    padding: var(--space-4) var(--space-2);
    background: var(--surface-sunken);
    border-right: var(--border-width) solid var(--separator);
  }

  [role="tablist"] {
    display: grid;
    gap: var(--space-1);
  }

  .section {
    width: 100%;
    padding: var(--space-2) var(--space-3);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text);
    font: inherit;
    text-align: left;
  }

  .section:hover {
    background: color-mix(in srgb, var(--text) 6%, transparent);
  }

  .section--active,
  .section--active:hover {
    background: color-mix(in srgb, var(--accent) 18%, transparent);
    font-weight: var(--font-weight-medium);
  }

  .section:focus-visible {
    outline: var(--focus-width) solid var(--focus-ring);
    outline-offset: -2px;
  }

  .panel {
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-5) var(--space-6);
  }
</style>
