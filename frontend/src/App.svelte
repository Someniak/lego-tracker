<script lang="ts">
  import { onMount } from "svelte";
  import { path, matchParam, navigate } from "./lib/router";
  import { bootLoaded, loadMe, loading, me, refresh, sessionExpired } from "./lib/stores";
  import Nav from "./components/Nav.svelte";
  import Toast from "./components/Toast.svelte";
  import LoginScreen from "./components/LoginScreen.svelte";

  import Collection from "./routes/Collection.svelte";
  import Dashboard from "./routes/Dashboard.svelte";
  import Parts from "./routes/Parts.svelte";
  import Prices from "./routes/Prices.svelte";
  import KitDetail from "./routes/KitDetail.svelte";
  import NotFound from "./routes/NotFound.svelte";

  onMount(loadMe);

  // Load the collection once there is a session, and again whenever a new one
  // starts (login sets `me`, so this effect is the one place that reacts to it).
  let loadedFor = $state<number | null>(null);
  $effect(() => {
    const user = $me;
    if (!user) {
      loadedFor = null;
      return;
    }
    if (loadedFor === user.id) return;
    loadedFor = user.id;
    void refresh();
  });

  // A 401 clears `me`; the login form then takes over. Bounce to the root so a
  // re-login does not land on a stale deep link.
  $effect(() => {
    if ($sessionExpired && $path !== "/") navigate("/", true);
  });

  const kitId = $derived(matchParam("/kit/:id", $path));
</script>

<svelte:head><title>LEGO Tracker</title></svelte:head>

{#if !$bootLoaded}
  <div class="flex flex-1 items-center justify-center">
    <p class="text-sm font-semibold text-steel">Loading your collection…</p>
  </div>
{:else if !$me}
  <main class="flex-1 overflow-y-auto">
    <LoginScreen />
  </main>
{:else}
  <Nav />
  <main class="flex-1 overflow-y-auto overscroll-contain">
    <div class="mx-auto max-w-6xl px-4 py-6 pb-[max(1.5rem,env(safe-area-inset-bottom))]">
      {#if kitId}
        <!-- Keyed so navigating between two kits remounts rather than reusing
             the previous kit's local state. -->
        {#key kitId}
          <KitDetail id={Number(kitId)} />
        {/key}
      {:else if $path === "/"}
        <Collection />
      {:else if $path === "/dashboard"}
        <Dashboard />
      {:else if $path === "/prices"}
        <Prices />
      {:else if $path === "/parts"}
        <Parts />
      {:else}
        <NotFound />
      {/if}
    </div>
  </main>
  {#if $loading}
    <!-- One unobtrusive progress hint for a refresh, rather than a spinner that
         replaces content the user is reading. -->
    <div class="fixed top-0 right-0 left-0 z-50 h-0.5 overflow-hidden bg-transparent" aria-hidden="true">
      <div class="h-full w-1/3 animate-pulse bg-yellow"></div>
    </div>
  {/if}
{/if}

<Toast />
