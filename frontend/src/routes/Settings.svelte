<script lang="ts">
  import { onMount } from "svelte";
  import { ApiError, api } from "../lib/api";
  import { flash } from "../lib/stores";
  import type { ChangePasswordIn, Settings, SettingsUpdate } from "../lib/types";
  import SecretSettingField from "../components/SecretSettingField.svelte";

  // Everything on this page is optional. Secrets are write-only: GET only tells
  // us whether each one is configured and where it came from, so secret inputs
  // start blank and are never filled from the response. Leaving a secret field
  // blank keeps the saved value; typing replaces it.
  let settings = $state<Settings | null>(null);
  let loadingSettings = $state(true);
  let loadError = $state("");
  let saving = $state(false);
  let error = $state("");

  let bricksetKeys = $state("");
  let publicPrices = $state(false);
  let gapMs = $state("3000");
  let rebrickableKey = $state("");
  let brickowlKey = $state("");
  let brickowlCountry = $state("");
  let bricklinkConsumerKey = $state("");
  let bricklinkConsumerSecret = $state("");
  let bricklinkTokenValue = $state("");
  let bricklinkTokenSecret = $state("");

  let bricksetApiBaseUrl = $state("");
  let bricksetPublicBaseUrl = $state("");
  let rebrickableApiBaseUrl = $state("");
  let brickowlApiBaseUrl = $state("");
  let brickowlPublicBaseUrl = $state("");
  let brickowlFxUrl = $state("");
  let bricklinkApiBaseUrl = $state("");
  let imageBaseUrl = $state("");

  let changingPassword = $state(false);
  let passwordError = $state("");
  let currentPassword = $state("");
  let newPassword = $state("");
  let confirmPassword = $state("");

  function apply(out: Settings) {
    settings = out;
    publicPrices = out.brickset_public_prices;
    gapMs = String(out.brickset_public_gap_ms);
    brickowlCountry = out.brickowl_country;
    bricksetApiBaseUrl = out.brickset_api_base_url ?? "";
    bricksetPublicBaseUrl = out.brickset_public_base_url ?? "";
    rebrickableApiBaseUrl = out.rebrickable_api_base_url ?? "";
    brickowlApiBaseUrl = out.brickowl_api_base_url ?? "";
    brickowlPublicBaseUrl = out.brickowl_public_base_url ?? "";
    brickowlFxUrl = out.brickowl_fx_url ?? "";
    bricklinkApiBaseUrl = out.bricklink_api_base_url ?? "";
    imageBaseUrl = out.image_base_url ?? "";
  }

  function clearSecretInputs() {
    bricksetKeys = "";
    rebrickableKey = "";
    brickowlKey = "";
    bricklinkConsumerKey = "";
    bricklinkConsumerSecret = "";
    bricklinkTokenValue = "";
    bricklinkTokenSecret = "";
  }

  function clearSecretInput(field: keyof SettingsUpdate) {
    switch (field) {
      case "brickset_api_keys":
        bricksetKeys = "";
        break;
      case "rebrickable_api_key":
        rebrickableKey = "";
        break;
      case "brickowl_api_key":
        brickowlKey = "";
        break;
      case "bricklink_consumer_key":
        bricklinkConsumerKey = "";
        break;
      case "bricklink_consumer_secret":
        bricklinkConsumerSecret = "";
        break;
      case "bricklink_token_value":
        bricklinkTokenValue = "";
        break;
      case "bricklink_token_secret":
        bricklinkTokenSecret = "";
        break;
    }
  }

  async function load() {
    loadingSettings = true;
    loadError = "";
    try {
      apply(await api.get<Settings>("/settings"));
    } catch (err) {
      loadError = err instanceof ApiError ? err.message : "Could not load settings.";
    } finally {
      loadingSettings = false;
    }
  }

  onMount(load);

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (saving || !settings) return;
    error = "";

    const gapText = String(gapMs).trim();
    const gap = Number.parseInt(gapText, 10);
    if (!/^\d+$/.test(gapText) || gap <= 0) {
      error = "Public Brickset spacing must be a whole number of milliseconds greater than zero.";
      return;
    }

    // Blank secret fields are omitted so they keep their saved values; only
    // the fields the user actually typed are sent. Optional endpoint overrides
    // are sent as-is (blank clears the app override back to the default/env).
    const payload: SettingsUpdate = {
      brickset_public_prices: publicPrices,
      brickset_public_gap_ms: gap,
      brickowl_country: brickowlCountry.trim(),
      brickset_api_base_url: bricksetApiBaseUrl.trim(),
      brickset_public_base_url: bricksetPublicBaseUrl.trim(),
      rebrickable_api_base_url: rebrickableApiBaseUrl.trim(),
      brickowl_api_base_url: brickowlApiBaseUrl.trim(),
      brickowl_public_base_url: brickowlPublicBaseUrl.trim(),
      brickowl_fx_url: brickowlFxUrl.trim(),
      bricklink_api_base_url: bricklinkApiBaseUrl.trim(),
      image_base_url: imageBaseUrl.trim(),
    };
    if (bricksetKeys.trim() !== "") payload.brickset_api_keys = bricksetKeys.trim();
    if (rebrickableKey.trim() !== "") payload.rebrickable_api_key = rebrickableKey.trim();
    if (brickowlKey.trim() !== "") payload.brickowl_api_key = brickowlKey.trim();
    if (bricklinkConsumerKey.trim() !== "") {
      payload.bricklink_consumer_key = bricklinkConsumerKey.trim();
    }
    if (bricklinkConsumerSecret.trim() !== "") {
      payload.bricklink_consumer_secret = bricklinkConsumerSecret.trim();
    }
    if (bricklinkTokenValue.trim() !== "") {
      payload.bricklink_token_value = bricklinkTokenValue.trim();
    }
    if (bricklinkTokenSecret.trim() !== "") {
      payload.bricklink_token_secret = bricklinkTokenSecret.trim();
    }

    saving = true;
    try {
      const out = await api.put<Settings>("/settings", payload);
      apply(out);
      clearSecretInputs();
      flash("Settings saved. Providers reloaded.");
    } catch (err) {
      error = err instanceof ApiError ? err.message : "Could not save settings.";
    } finally {
      saving = false;
    }
  }

  async function removeSecret(field: keyof SettingsUpdate, label: string) {
    if (saving || !settings) return;
    error = "";
    saving = true;
    try {
      // An empty secret deletes the app override and falls back to the env.
      const out = await api.put<Settings>("/settings", { [field]: "" });
      apply(out);
      clearSecretInput(field);
      flash(`${label} removed. Providers reloaded.`);
    } catch (err) {
      error = err instanceof ApiError ? err.message : "Could not remove that saved key.";
    } finally {
      saving = false;
    }
  }

  async function changePassword(event: SubmitEvent) {
    event.preventDefault();
    if (changingPassword) return;
    passwordError = "";

    if (currentPassword === "") {
      passwordError = "Enter your current password.";
      return;
    }
    const newLength = [...newPassword].length;
    if (newLength < 8) {
      passwordError = "Use at least 8 characters.";
      return;
    }
    if (newLength > 128) {
      passwordError = "Use at most 128 characters.";
      return;
    }
    if (newPassword === currentPassword) {
      passwordError = "Choose a new password different from your current one.";
      return;
    }
    if (newPassword !== confirmPassword) {
      passwordError = "The new passwords do not match.";
      return;
    }

    changingPassword = true;
    try {
      const payload: ChangePasswordIn = {
        current_password: currentPassword,
        new_password: newPassword,
      };
      await api.post<void>("/auth/password", payload);
      currentPassword = "";
      newPassword = "";
      confirmPassword = "";
      flash("Password changed. Other sessions were signed out.");
    } catch (err) {
      passwordError = err instanceof ApiError ? err.message : "Could not change the password.";
    } finally {
      changingPassword = false;
    }
  }
</script>

<svelte:head><title>Settings · LEGO Tracker</title></svelte:head>

<div>
  <h1 class="text-3xl text-brick">Settings</h1>
  <p class="mt-0.5 max-w-3xl text-sm text-steel">
    Every setting here is optional. Saved keys are write-only — they are never shown again,
    and providers reload without a restart.
  </p>
</div>

{#if loadingSettings && !settings}
  <p class="py-10 text-center text-sm text-steel">Loading settings…</p>
{:else if loadError && !settings}
  <div class="card mt-5 text-center">
    <p class="text-sm font-semibold text-brick">{loadError}</p>
    <button class="btn-ghost mt-3" onclick={load}>Retry</button>
  </div>
{:else if settings}
  <form onsubmit={save} class="mt-4 space-y-3">
    {#if error}
      <p
        class="rounded-stud border-2 border-brick/30 bg-brick/8 px-3 py-2 text-sm font-semibold text-brick"
        role="alert"
      >
        {error}
      </p>
    {/if}

    <section class="card space-y-3 p-4" aria-labelledby="settings-providers-title">
      <div class="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1">
        <h2 id="settings-providers-title" class="text-lg">
          Providers <span class="text-xs font-semibold tracking-wide text-steel uppercase">Optional</span>
        </h2>
        <p class="text-xs text-steel">
          Nothing here is required; keyless public fallbacks keep working. Leave a key blank
          to keep the saved value.
        </p>
      </div>

      <div class="space-y-2 border-t-2 border-plate pt-3">
        <h3 class="section-title">Brickset</h3>
        <div class="grid gap-3 sm:grid-cols-2">
          <div class="sm:col-span-2">
            <SecretSettingField
              id="settings-brickset-keys"
              label="Brickset API keys (optional)"
              status={settings.brickset_api_keys}
              bind:value={bricksetKeys}
              multiline
              removeLabel="Remove saved key"
              placeholder={settings.brickset_api_keys.configured
                ? "Saved keys are hidden — paste new keys to replace them"
                : "One key, or several separated by commas or newlines"}
              disabled={saving}
              onremove={() => removeSecret("brickset_api_keys", "Saved Brickset API keys")}
            />
          </div>
          <label class="flex cursor-pointer items-start gap-2 text-xs font-semibold text-night">
            <input
              type="checkbox"
              class="mt-0.5 h-4 w-4 accent-brick"
              bind:checked={publicPrices}
              disabled={saving}
            />
            <span>
              Public Brickset price fallback (optional)
              <span class="block font-normal text-steel">
                Slower public page for conditions keyed providers leave missing.
              </span>
            </span>
          </label>
          <div>
            <label class="label" for="settings-brickset-gap">
              Public Brickset spacing in ms (optional)
            </label>
            <input
              id="settings-brickset-gap"
              class="field"
              type="number"
              min="1"
              step="1"
              bind:value={gapMs}
              disabled={saving}
            />
          </div>
        </div>
      </div>

      <div class="space-y-2 border-t-2 border-plate pt-3">
        <h3 class="section-title">Catalog &amp; market keys</h3>
        <div class="grid gap-3 sm:grid-cols-2 lg:grid-cols-[1fr_1fr_8rem]">
          <SecretSettingField
            id="settings-rebrickable-key"
            label="Rebrickable API key (optional)"
            status={settings.rebrickable_api_key}
            bind:value={rebrickableKey}
            removeLabel="Remove saved key"
            disabled={saving}
            onremove={() => removeSecret("rebrickable_api_key", "Saved Rebrickable API key")}
          />
          <SecretSettingField
            id="settings-brickowl-key"
            label="BrickOwl API key (optional)"
            status={settings.brickowl_api_key}
            bind:value={brickowlKey}
            removeLabel="Remove saved key"
            disabled={saving}
            onremove={() => removeSecret("brickowl_api_key", "Saved BrickOwl API key")}
          />
          <div>
            <label class="label" for="settings-brickowl-country">BrickOwl country (optional)</label>
            <input
              id="settings-brickowl-country"
              class="field"
              bind:value={brickowlCountry}
              placeholder="BE"
              maxlength="2"
              autocomplete="off"
              spellcheck="false"
              disabled={saving}
            />
          </div>
        </div>
      </div>

      <div class="space-y-2 border-t-2 border-plate pt-3">
        <h3 class="section-title">BrickLink OAuth (optional — needs all four)</h3>
        <div class="grid gap-3 sm:grid-cols-2">
          <SecretSettingField
            id="settings-bricklink-consumer-key"
            label="Consumer key"
            status={settings.bricklink_consumer_key}
            bind:value={bricklinkConsumerKey}
            disabled={saving}
            onremove={() =>
              removeSecret("bricklink_consumer_key", "Saved BrickLink consumer key")}
          />
          <SecretSettingField
            id="settings-bricklink-consumer-secret"
            label="Consumer secret"
            status={settings.bricklink_consumer_secret}
            bind:value={bricklinkConsumerSecret}
            disabled={saving}
            onremove={() =>
              removeSecret("bricklink_consumer_secret", "Saved BrickLink consumer secret")}
          />
          <SecretSettingField
            id="settings-bricklink-token-value"
            label="Token value"
            status={settings.bricklink_token_value}
            bind:value={bricklinkTokenValue}
            disabled={saving}
            onremove={() =>
              removeSecret("bricklink_token_value", "Saved BrickLink token value")}
          />
          <SecretSettingField
            id="settings-bricklink-token-secret"
            label="Token secret"
            status={settings.bricklink_token_secret}
            bind:value={bricklinkTokenSecret}
            disabled={saving}
            onremove={() =>
              removeSecret("bricklink_token_secret", "Saved BrickLink token secret")}
          />
        </div>
      </div>
    </section>

    <details class="card p-4">
      <summary class="cursor-pointer text-sm font-semibold text-night">
        Advanced endpoint overrides
        <span class="font-normal text-steel">(all optional)</span>
      </summary>
      <p class="mt-2 text-xs text-steel">
        Only for local fixtures, mocks or a self-hosted proxy. Leave blank to use each
        provider's public default (or environment override).
      </p>
      <div class="mt-3 grid gap-3 sm:grid-cols-2">
        <div>
          <label class="label" for="settings-brickset-api-base-url">
            Brickset API base URL (optional)
          </label>
          <input
            id="settings-brickset-api-base-url"
            class="field font-mono text-xs"
            bind:value={bricksetApiBaseUrl}
            placeholder="https://brickset.com/api/v3.asmx"
            autocomplete="off"
            spellcheck="false"
            disabled={saving}
          />
        </div>
        <div>
          <label class="label" for="settings-brickset-public-base-url">
            Public Brickset set page base URL (optional)
          </label>
          <input
            id="settings-brickset-public-base-url"
            class="field font-mono text-xs"
            bind:value={bricksetPublicBaseUrl}
            placeholder="https://brickset.com/sets"
            autocomplete="off"
            spellcheck="false"
            disabled={saving}
          />
        </div>
        <div>
          <label class="label" for="settings-rebrickable-api-base-url">
            Rebrickable API base URL (optional)
          </label>
          <input
            id="settings-rebrickable-api-base-url"
            class="field font-mono text-xs"
            bind:value={rebrickableApiBaseUrl}
            placeholder="https://rebrickable.com/api/v3"
            autocomplete="off"
            spellcheck="false"
            disabled={saving}
          />
        </div>
        <div>
          <label class="label" for="settings-brickowl-api-base-url">
            BrickOwl API base URL (optional)
          </label>
          <input
            id="settings-brickowl-api-base-url"
            class="field font-mono text-xs"
            bind:value={brickowlApiBaseUrl}
            placeholder="https://api.brickowl.com/v1"
            autocomplete="off"
            spellcheck="false"
            disabled={saving}
          />
        </div>
        <div>
          <label class="label" for="settings-brickowl-public-base-url">
            BrickOwl public catalog base URL (optional)
          </label>
          <input
            id="settings-brickowl-public-base-url"
            class="field font-mono text-xs"
            bind:value={brickowlPublicBaseUrl}
            placeholder="https://www.brickowl.com/catalog"
            autocomplete="off"
            spellcheck="false"
            disabled={saving}
          />
        </div>
        <div>
          <label class="label" for="settings-brickowl-fx-url">
            BrickOwl FX XML URL (optional)
          </label>
          <input
            id="settings-brickowl-fx-url"
            class="field font-mono text-xs"
            bind:value={brickowlFxUrl}
            placeholder="https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml"
            autocomplete="off"
            spellcheck="false"
            disabled={saving}
          />
        </div>
        <div>
          <label class="label" for="settings-bricklink-api-base-url">
            BrickLink API base URL (optional)
          </label>
          <input
            id="settings-bricklink-api-base-url"
            class="field font-mono text-xs"
            bind:value={bricklinkApiBaseUrl}
            placeholder="https://api.bricklink.com/api/store/v1"
            autocomplete="off"
            spellcheck="false"
            disabled={saving}
          />
        </div>
        <div>
          <label class="label" for="settings-image-base-url">Image CDN base URL (optional)</label>
          <input
            id="settings-image-base-url"
            class="field font-mono text-xs"
            bind:value={imageBaseUrl}
            placeholder="Blank uses the live image CDNs"
            autocomplete="off"
            spellcheck="false"
            disabled={saving}
          />
        </div>
      </div>
    </details>

    <p class="text-xs text-steel">
      Deployment settings (database path, bind address, session cookies, logging and first
      account) remain environment variables and need a restart to change.
    </p>

    <div class="flex justify-end">
      <button type="submit" class="btn-primary" disabled={saving}>
        {saving ? "Saving…" : "Save settings"}
      </button>
    </div>
  </form>
{/if}

<section class="card mt-4 space-y-3 p-4" aria-labelledby="settings-password-title">
  <div>
    <h2 id="settings-password-title" class="text-lg">Change password</h2>
    <p class="mt-0.5 text-xs text-steel">
      Changing your password signs out every other session and keeps this one signed in.
    </p>
  </div>
  <form onsubmit={changePassword} class="space-y-3">
    {#if passwordError}
      <p
        class="rounded-stud border-2 border-brick/30 bg-brick/8 px-3 py-2 text-sm font-semibold text-brick"
        role="alert"
      >
        {passwordError}
      </p>
    {/if}
    <div class="grid gap-3 sm:grid-cols-3">
      <div>
        <label class="label" for="settings-current-password">Current password</label>
        <input
          id="settings-current-password"
          class="field"
          type="password"
          bind:value={currentPassword}
          autocomplete="current-password"
          disabled={changingPassword}
          required
        />
      </div>
      <div>
        <label class="label" for="settings-new-password">New password</label>
        <input
          id="settings-new-password"
          class="field"
          type="password"
          bind:value={newPassword}
          autocomplete="new-password"
          disabled={changingPassword}
          required
        />
        <p class="mt-1 text-xs text-steel">At least 8 characters.</p>
      </div>
      <div>
        <label class="label" for="settings-confirm-password">Confirm new password</label>
        <input
          id="settings-confirm-password"
          class="field"
          type="password"
          bind:value={confirmPassword}
          autocomplete="new-password"
          disabled={changingPassword}
          required
        />
      </div>
    </div>
    <div class="flex justify-end">
      <button type="submit" class="btn-primary" disabled={changingPassword}>
        {changingPassword ? "Changing…" : "Change password"}
      </button>
    </div>
  </form>
</section>
