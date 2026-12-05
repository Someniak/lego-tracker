<script lang="ts">
  import { api, ApiError } from "../lib/api";
  import { loadMe, me, registrationOpen, sessionExpired } from "../lib/stores";
  import type { User } from "../lib/types";

  // One form for both jobs. Whether a "create account" affordance appears is the
  // server's answer (`/auth/registration-open`), not a guess: an existing
  // instance is closed and offering the tab would be a dead end.
  let mode = $state<"login" | "register">("login");
  let email = $state("");
  let name = $state("");
  let password = $state("");
  let error = $state("");
  let busy = $state(false);

  const canRegister = $derived($registrationOpen === true);
  const showRegister = $derived(mode === "register" && canRegister);

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    error = "";
    busy = true;
    try {
      const user = showRegister
        ? await api.post<User>("/auth/register", { email, name, password })
        : await api.post<User>("/auth/login", { email, password });
      sessionExpired.set(false);
      me.set(user);
      // Re-run the boot load so the collection is fetched for this session.
      await loadMe();
    } catch (err) {
      error = err instanceof ApiError ? err.message : "Something went wrong.";
    } finally {
      busy = false;
    }
  }
</script>

<div class="flex min-h-full items-center justify-center p-4">
  <div class="w-full max-w-sm">
    <!-- Masthead: the app's identity for the one screen that has no nav. -->
    <div class="mb-6 text-center">
      <span
        class="mx-auto mb-3 flex h-14 w-14 items-center justify-center rounded-stud bg-brick text-white shadow-crisp"
        aria-hidden="true"
      >
        <svg viewBox="0 0 24 24" class="h-8 w-8" fill="currentColor">
          <rect x="2" y="9" width="20" height="12" rx="1" />
          <rect x="5" y="4" width="5" height="5" rx="1" />
          <rect x="14" y="4" width="5" height="5" rx="1" />
        </svg>
      </span>
      <h1 class="text-3xl text-night">LEGO Tracker</h1>
      <p class="mt-1 text-sm text-steel">Your kits, your pieces, your collection's worth.</p>
    </div>

    <div class="card">
      {#if $sessionExpired}
        <p class="mb-4 rounded-stud border-2 border-yellow/50 bg-yellow/15 px-3 py-2 text-sm text-night">
          Your session expired. Log in again to continue.
        </p>
      {/if}

      {#if canRegister}
        <!-- Segmented control: only worth showing when there is a choice. -->
        <div class="mb-4 grid grid-cols-2 gap-1 rounded-stud bg-plate/40 p-1" role="tablist">
          <button
            role="tab"
            aria-selected={!showRegister}
            class="rounded-stud px-3 py-1.5 text-sm font-semibold transition
                   {!showRegister ? 'bg-white text-brick shadow-plate' : 'text-steel'}"
            onclick={() => {
              mode = "login";
              error = "";
            }}
          >
            Log in
          </button>
          <button
            role="tab"
            aria-selected={showRegister}
            class="rounded-stud px-3 py-1.5 text-sm font-semibold transition
                   {showRegister ? 'bg-white text-brick shadow-plate' : 'text-steel'}"
            onclick={() => {
              mode = "register";
              error = "";
            }}
          >
            Create account
          </button>
        </div>
      {/if}

      <form onsubmit={submit} class="space-y-3">
        {#if showRegister}
          <div>
            <label class="label" for="login-name">Name</label>
            <input id="login-name" class="field" bind:value={name} autocomplete="name" />
          </div>
        {/if}

        <div>
          <label class="label" for="login-email">Email</label>
          <input
            id="login-email"
            class="field"
            type="email"
            bind:value={email}
            autocomplete="username"
            required
          />
        </div>

        <div>
          <label class="label" for="login-password">Password</label>
          <input
            id="login-password"
            class="field"
            type="password"
            bind:value={password}
            autocomplete={showRegister ? "new-password" : "current-password"}
            required
          />
          {#if showRegister}
            <p class="mt-1 text-xs text-steel">At least 8 characters.</p>
          {/if}
        </div>

        {#if error}
          <p class="rounded-stud border-2 border-brick/30 bg-brick/8 px-3 py-2 text-sm font-semibold text-brick" role="alert">
            {error}
          </p>
        {/if}

        <button type="submit" class="btn-primary w-full" disabled={busy}>
          {busy ? "Working…" : showRegister ? "Create my collection" : "Log in"}
        </button>
      </form>
    </div>

    {#if $registrationOpen === false}
      <p class="mt-4 text-center text-xs text-steel">
        This instance is for one collector. Ask the owner for access.
      </p>
    {/if}
  </div>
</div>
