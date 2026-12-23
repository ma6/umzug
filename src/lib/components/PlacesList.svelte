<script lang="ts">
  // The places Umzug copies between: OneDrive, Nextcloud and folders on
  // the Mac. Accounts are connected in the browser, folders through the
  // system's folder dialog; removing asks first and says that the folder
  // or account itself stays.
  import { onMount } from "svelte";
  import { isTauri } from "@tauri-apps/api/core";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { t } from "$lib/i18n/index.svelte";
  import { displayPath, places } from "$lib/accounts.svelte";
  import { connect } from "$lib/nextcloud.svelte";
  import { onedrive } from "$lib/onedrive.svelte";
  import NextcloudConnect from "./NextcloudConnect.svelte";
  import OneDriveConnect from "./OneDriveConnect.svelte";
  import { wizard } from "$lib/wizard.svelte";

  onMount(() => {
    void places.load();
    const stopNextcloud = connect.listen();
    const stopOneDrive = onedrive.listen();
    const stopLogins = () => {
      stopNextcloud();
      stopOneDrive();
    };
    if (!isTauri()) return stopLogins;
    // A folder may have been moved in the Finder meanwhile.
    const stop = getCurrentWindow().onFocusChanged(({ payload: focused }) => {
      if (focused) void places.load();
    });
    return () => {
      stopLogins();
      void stop.then((f) => f());
    };
  });
</script>

<section class="places" aria-labelledby="places-title">
  <h1 id="places-title">{t("places.title")}</h1>
  <p class="text-secondary">{t("places.intro")}</p>

  {#if places.loaded && places.list.length === 0 && !places.error}
    <p>{t("places.empty")}</p>
  {/if}

  {#if places.list.length > 0}
    <ul class="places__list">
      {#each places.list as place (place.id)}
        <li class={["place", !place.available && "place--missing"]}>
          <svg class="place__icon" viewBox="0 0 24 24" aria-hidden="true">
            {#if place.kind === "local"}
              <path d="M3 6.5A1.5 1.5 0 0 1 4.5 5h4.6l2 2h8.4A1.5 1.5 0 0 1 21 8.5v9a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z" />
            {:else}
              <path d="M7 19a5 5 0 0 1-.6-9.96A6 6 0 0 1 18 9a4.5 4.5 0 0 1-.5 10z" />
            {/if}
          </svg>
          <div class="place__text">
            <span class="place__label">{place.label}</span>
            <span class="place__detail text-secondary selectable">
              {place.path ? displayPath(place.path, places.home) : (place.host ?? t(`places.kind.${place.kind}`))}
            </span>
            {#if place.provider}
              <span class="place__note text-secondary">{t(`places.provider.${place.provider}`)}</span>
            {/if}
            {#if !place.available}
              <span class="place__problem">{t("places.missing")}</span>
            {/if}
          </div>
          <button
            class="button"
            type="button"
            aria-label={t("places.removeLabel", { label: place.label })}
            onclick={() => void places.remove(place)}
          >
            {t("places.remove")}
          </button>
        </li>
      {/each}
    </ul>
  {/if}

  {#if places.error}
    <p class="places__error" role="alert">{places.error}</p>
  {/if}

  <OneDriveConnect />
  <NextcloudConnect />

  {#if connect.phase.name === "idle" && onedrive.phase.name === "idle"}
    <div class="places__actions">
      {#if onedrive.available}
        <button class="button button--primary" type="button" onclick={() => void onedrive.start()}>
          {t("places.connectOneDrive")}
        </button>
      {/if}
      <button class={["button", !onedrive.available && "button--primary"]} type="button" onclick={() => connect.open()}>
        {t("places.connectNextcloud")}
      </button>
      <button class="button" type="button" onclick={() => void places.addFolder()}>
        {t("places.addFolder")}
      </button>
    </div>
  {/if}

  <div class="places__next">
    {#if places.loaded && places.list.length < 2}
      <p class="text-secondary">{t("wizard.needTwo")}</p>
    {/if}
    <button class="button button--primary" type="button" disabled={places.list.length < 2} onclick={() => wizard.go("choose")}>
      {t("wizard.next")}
    </button>
  </div>
</section>

<style>
  .places {
    display: grid;
    gap: var(--space-3);
    max-width: var(--measure);
  }

  .places__list {
    display: grid;
    margin: 0;
    padding: 0;
    list-style: none;
    border-radius: var(--radius-lg);
    background: var(--surface-raised);
    box-shadow: 0 0 0 var(--border-width) var(--separator);
  }

  .place {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3);
  }

  .place + .place {
    border-top: var(--border-width) solid var(--separator);
  }

  .place__icon {
    width: 24px;
    height: 24px;
    fill: var(--accent-ink);
  }

  .place--missing .place__icon {
    fill: var(--text-secondary);
  }

  .place__text {
    display: grid;
    gap: var(--space-1);
    min-width: 0;
  }

  .place__label {
    font-weight: var(--font-weight-medium);
    overflow-wrap: anywhere;
  }

  .place__detail {
    font-size: var(--font-size-sm);
    overflow-wrap: anywhere;
  }

  .place__problem {
    font-size: var(--font-size-sm);
    color: var(--status-warning);
  }

  .places__actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .place__note {
    font-size: var(--font-size-sm);
  }

  .places__next {
    display: grid;
    justify-items: end;
    gap: var(--space-2);
    padding-top: var(--space-3);
    border-top: var(--border-width) solid var(--separator);
  }

  .places__error {
    color: var(--status-error);
  }
</style>
