<script lang="ts">
  import { me, logout } from "../lib/stores";
  import { link, path } from "../lib/router";

  // Primary navigation. The collection screen is the home; the dashboard is the
  // worth/pieces view; parts is the bulk inventory.
  //
  // Labels are literal rather than i18n keys: the app is English-only, and a
  // translation layer nobody uses is one more thing to keep in sync.
  const links = [
    { href: "/", label: "Collection" },
    { href: "/dashboard", label: "Dashboard" },
    { href: "/prices", label: "Prices" },
    { href: "/parts", label: "Loose parts" },
  ] as const;

  // Which link is current, derived from the path so every route (including a
  // deep-linked kit) still highlights its section.
  const activeHref = $derived(
    $path === "/dashboard" || $path.startsWith("/dashboard")
      ? "/dashboard"
      : $path === "/prices" || $path.startsWith("/prices")
        ? "/prices"
        : $path === "/parts" || $path.startsWith("/parts")
          ? "/parts"
          : "/",
  );
</script>

<header class="shrink-0 border-b-2 border-brick bg-brick text-white">
  <div class="mx-auto flex max-w-6xl items-center gap-3 px-4 py-2.5">
    <!-- Wordmark: a brick glyph plus the name, both doubling as the home link. -->
    <a href="/" use:link class="mr-auto flex items-center gap-2.5" aria-label="LEGO Tracker — home">
      <span class="flex h-8 w-8 items-center justify-center rounded-stud bg-yellow text-brick" aria-hidden="true">
        <svg viewBox="0 0 24 24" class="h-5 w-5" fill="currentColor">
          <rect x="2" y="9" width="20" height="12" rx="1" />
          <rect x="5" y="4" width="5" height="5" rx="1" />
          <rect x="14" y="4" width="5" height="5" rx="1" />
        </svg>
      </span>
      <span class="font-display text-lg leading-none tracking-tight">LEGO Tracker</span>
    </a>

    <nav class="flex items-center gap-1 overflow-x-auto" aria-label="Main">
      {#each links as item (item.href)}
        <a
          href={item.href}
          use:link
          aria-current={activeHref === item.href ? "page" : undefined}
          class="shrink-0 rounded-stud px-3 py-2 text-sm font-semibold transition
                 {activeHref === item.href
            ? 'bg-white/15 text-white'
            : 'text-white/75 hover:bg-white/10 hover:text-white'}"
        >
          {item.label}
        </a>
      {/each}
    </nav>

    {#if $me}
      <div class="flex items-center gap-2 border-l border-white/25 pl-3">
        <span class="hidden text-xs text-white/75 sm:block" title={$me.email}>{$me.name}</span>
        <button
          class="rounded-stud px-2.5 py-1.5 text-xs font-semibold text-white/85 transition hover:bg-white/15 hover:text-white"
          onclick={() => logout()}
        >
          Log out
        </button>
      </div>
    {/if}
  </div>
</header>
