<script lang="ts">
  // About window: icon, version, links, the app's licence and the
  // third-party notices bundled with it. Opened from the app menu.
  import { getVersion } from "@tauri-apps/api/app";
  import { invoke, isTauri } from "@tauri-apps/api/core";
  import { tick } from "svelte";
  import { LogicalSize } from "@tauri-apps/api/dpi";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { i18n, t } from "$lib/i18n/index.svelte";
  import { REPO_URL, WEBSITE_URL } from "$lib/links";

  type Kind = "license" | "notices";

  let version = $state<string | null>(null);
  let shown = $state<Kind | null>(null);
  let text = $state("");
  let error = $state<string | null>(null);

  $effect(() => {
    const title = t("about.title");
    if (isTauri()) void getCurrentWindow().setTitle(title);
    document.title = title;
  });

  $effect(() => {
    if (isTauri()) void getVersion().then((v) => (version = v));
  });

  /** Height while a licence text is shown; the user may make it taller. */
  const OPEN_HEIGHT = 640;
  let page: HTMLElement;
  /** Title bar, which macOS counts into the window's inner height. */
  let titleBar: number | null = null;

  // Compact while only the facts are shown, taller with a licence text.
  async function fitWindow() {
    if (!isTauri()) return;
    await tick();
    const win = getCurrentWindow();
    const size = (await win.innerSize()).toLogical(await win.scaleFactor());
    // Measured once, before the first resize: later innerHeight may lag behind.
    titleBar ??= Math.max(0, size.height - window.innerHeight);
    const height = shown ? Math.max(size.height, OPEN_HEIGHT) : Math.ceil(page.offsetHeight + titleBar);
    // Always set: another run may have changed the size since it was read.
    await win.setSize(new LogicalSize(size.width, height));
  }

  $effect(() => {
    void shown;
    void version;
    // The language arrives after the first paint and may change later.
    void i18n.locale;
    void fitWindow();
  });

  /** Links open in the default browser, never in the app window. */
  function open(event: MouseEvent, url: string) {
    if (!isTauri()) return;
    event.preventDefault();
    void openUrl(url);
  }

  async function show(kind: Kind) {
    if (shown === kind) {
      shown = null;
      return;
    }
    shown = kind;
    text = "";
    error = null;
    try {
      text = isTauri() ? await invoke<string>("licence_text", { kind }) : "";
    } catch {
      error = t("about.unavailable");
    }
  }
</script>

<main class={["about", { "about--open": shown }]} bind:this={page}>
  <header>
    <img class="icon" src="/app-icon.png" alt="" width="96" height="96" />
    <h1>{t("app.name")}</h1>
    {#if version}<p class="text-secondary">{t("about.version", { version })}</p>{/if}
    <p>{t("about.tagline")}</p>
    <p class="text-secondary">{t("about.licence")}</p>
    <p class="links">
      <a href={REPO_URL} title={t("about.opensInBrowser")} onclick={(e) => open(e, REPO_URL)}>{t("about.github")}</a>
      <span aria-hidden="true">·</span>
      <a href={WEBSITE_URL} title={t("about.opensInBrowser")} onclick={(e) => open(e, WEBSITE_URL)}
        >{t("about.website")}</a
      >
    </p>
  </header>

  <div class="actions">
    <button class="button" type="button" aria-expanded={shown === "license"} onclick={() => show("license")}>
      {t("about.showLicense")}
    </button>
    <button class="button" type="button" aria-expanded={shown === "notices"} onclick={() => show("notices")}>
      {t("about.showNotices")}
    </button>
  </div>

  {#if shown}
    {#if error}
      <p role="alert">{error}</p>
    {:else}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <pre
        class="text selectable"
        tabindex="0"
        aria-label={shown === "license" ? t("about.showLicense") : t("about.showNotices")}>{text}</pre>
    {/if}
  {/if}
</main>

<style>
  .about {
    display: grid;
    grid-template-rows: auto auto 1fr;
    gap: var(--space-4);
    padding: var(--space-5) var(--space-6);
    background: var(--window);
  }

  .about--open {
    height: 100vh;
  }

  header {
    display: grid;
    justify-items: center;
    gap: var(--space-1);
    text-align: center;
  }

  .icon {
    display: block;
    width: 96px;
    height: 96px;
    margin-bottom: var(--space-2);
  }

  .links {
    display: flex;
    gap: var(--space-2);
    margin-top: var(--space-1);
  }

  .links a {
    color: var(--accent-ink);
  }

  .links span {
    color: var(--text-secondary);
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: var(--space-2);
  }

  .text {
    min-height: 0;
    margin: 0;
    padding: var(--space-3);
    overflow: auto;
    font-family: var(--font-mono);
    font-size: var(--font-size-sm);
    white-space: pre-wrap;
    background: var(--surface-sunken);
    border-radius: var(--radius);
  }
</style>
