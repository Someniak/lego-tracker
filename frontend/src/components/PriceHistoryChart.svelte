<script lang="ts">
  import { euro, shortDate, shortDateTime } from "../lib/format";
  import type { PriceHistoryPoint } from "../lib/types";

  let { points }: { points: PriceHistoryPoint[] } = $props();

  const WIDTH = 640;
  const HEIGHT = 190;
  const LEFT = 52;
  const RIGHT = 14;
  const TOP = 14;
  const BOTTOM = 30;

  const axis = new Intl.NumberFormat("en-IE", {
    style: "currency",
    currency: "EUR",
    maximumFractionDigits: 0,
  });

  type Dot = {
    x: number;
    y: number;
    key: string;
    name: string;
    value: string;
    when: string;
    latest: boolean;
  };

  let activeKey = $state<string | null>(null);

  function round1(value: number): number {
    return Math.round(value * 10) / 10;
  }

  function valueAt(
    sorted: Array<{ point: PriceHistoryPoint }>,
    kind: "new" | "used",
  ): number | null {
    for (let i = sorted.length - 1; i >= 0; i--) {
      const value =
        kind === "new" ? sorted[i].point.unopened_cents : sorted[i].point.opened_cents;
      if (value !== null) return value;
    }
    return null;
  }

  const chart = $derived.by(() => {
    const sorted = [...points]
      .map((point, index) => ({ point, index, ms: Date.parse(point.fetched_at) }))
      .filter((entry) => Number.isFinite(entry.ms))
      .sort((a, b) => a.ms - b.ms || a.index - b.index)
      .slice(-14);

    const values = sorted.flatMap(({ point }) =>
      [point.unopened_cents, point.opened_cents].filter(
        (value): value is number => value !== null && value > 0,
      ),
    );
    if (sorted.length === 0 || values.length === 0) {
      return {
        hasData: false,
        grid: [] as Array<{ y: number; label: string }>,
        newLine: "",
        newDots: [] as Dot[],
        usedLine: "",
        usedDots: [] as Dot[],
        xTicks: [] as Array<{ x: number; label: string; anchor: "start" | "middle" | "end" }>,
        summary: "No price chart yet",
      };
    }

    const lowData = Math.min(...values);
    const highData = Math.max(...values);
    const pad =
      lowData === highData
        ? Math.max(100, Math.round(highData * 0.05))
        : Math.max(50, Math.round((highData - lowData) * 0.12));
    const low = Math.max(0, lowData - pad);
    const high = highData + pad;
    const t0 = sorted[0].ms;
    const t1 = sorted[sorted.length - 1].ms;
    const plotWidth = WIDTH - LEFT - RIGHT;
    const plotHeight = HEIGHT - TOP - BOTTOM;

    const xOf = (ms: number) =>
      t1 === t0 ? LEFT + plotWidth / 2 : LEFT + ((ms - t0) / (t1 - t0)) * plotWidth;
    const yOf = (cents: number) =>
      TOP + (1 - (cents - low) / (high - low)) * plotHeight;

    const grid = [high, (high + low) / 2, low].map((value) => ({
      y: round1(yOf(value)),
      label: axis.format(value / 100),
    }));

    const series = (
      kind: "new" | "used",
      valueOf: (point: PriceHistoryPoint) => number | null,
    ) => {
      const dots: Dot[] = [];
      for (const [index, entry] of sorted.entries()) {
        const cents = valueOf(entry.point);
        if (cents === null || cents <= 0) continue;
        const name = kind === "new" ? "New" : "Used";
        const when = shortDateTime(entry.point.fetched_at);
        const value = euro(cents);
        dots.push({
          x: round1(xOf(entry.ms)),
          y: round1(yOf(cents)),
          key: `${entry.point.fetched_at}:${index}:${kind}`,
          name,
          value,
          when,
          latest: entry.ms === t1,
        });
      }
      return {
        dots,
        line: dots.map((dot) => `${dot.x},${dot.y}`).join(" "),
      };
    };

    const newSeries = series("new", (point) => point.unopened_cents);
    const usedSeries = series("used", (point) => point.opened_cents);

    const sameDay =
      new Date(sorted[0].ms).toDateString() ===
      new Date(sorted[sorted.length - 1].ms).toDateString();
    const tickIndexes =
      sorted.length === 1
        ? [0]
        : sorted.length === 2
          ? [0, 1]
          : [0, Math.floor((sorted.length - 1) / 2), sorted.length - 1];
    const xTicks = [...new Set(tickIndexes)].map((index, order, all) => {
      const entry = sorted[index];
      const label = sameDay
        ? new Date(entry.ms).toLocaleTimeString("en-GB", {
            hour: "2-digit",
            minute: "2-digit",
          })
        : shortDate(entry.point.fetched_at);
      return {
        x: round1(xOf(entry.ms)),
        label,
        anchor: (order === 0
          ? "start"
          : order === all.length - 1
            ? "end"
            : "middle") as "start" | "middle" | "end",
      };
    });

    const summary = [
      newSeries.dots.length > 0
        ? `New ${euro(valueAt(sorted, "new"))}`
        : "New unknown",
      usedSeries.dots.length > 0
        ? `Used ${euro(valueAt(sorted, "used"))}`
        : "Used unknown",
    ].join(", ");

    return {
      hasData: true,
      grid,
      newLine: newSeries.line,
      newDots: newSeries.dots,
      usedLine: usedSeries.line,
      usedDots: usedSeries.dots,
      xTicks,
      summary: `Price trend, latest ${summary}`,
    };
  });

  const active = $derived(
    activeKey === null
      ? null
      : [...chart.newDots, ...chart.usedDots].find((dot) => dot.key === activeKey) ?? null,
  );

  const tooltip = $derived.by(() => {
    if (!active) return null;
    return {
      left: Math.min(84, Math.max(16, (active.x / WIDTH) * 100)),
      top: (active.y / HEIGHT) * 100,
      below: active.y < 55,
    };
  });
</script>

{#if chart.hasData}
  <div class="relative">
    <svg
      viewBox="0 0 {WIDTH} {HEIGHT}"
      class="h-auto w-full"
      role="img"
      aria-label={chart.summary}
    >
      {#each chart.grid as line, index (index)}
        <line
          x1={LEFT}
          x2={WIDTH - RIGHT}
          y1={line.y}
          y2={line.y}
          stroke="#dcdcdc"
          stroke-width="1"
          stroke-dasharray={index < chart.grid.length - 1 ? "3 4" : undefined}
        />
        <text
          x={LEFT - 8}
          y={line.y + 3.5}
          text-anchor="end"
          fill="#5a6b7c"
          font-size="10"
          font-family="Inter, system-ui, sans-serif"
        >
          {line.label}
        </text>
      {/each}

      {#each chart.xTicks as tick}
        <text
          x={tick.x}
          y={HEIGHT - 8}
          text-anchor={tick.anchor}
          fill="#5a6b7c"
          font-size="10"
          font-family="Inter, system-ui, sans-serif"
        >
          {tick.label}
        </text>
      {/each}

      {#if chart.usedLine}
        <polyline
          points={chart.usedLine}
          fill="none"
          stroke="#2f6da8"
          stroke-width="2"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
      {/if}
      {#if chart.newLine}
        <polyline
          points={chart.newLine}
          fill="none"
          stroke="#c4281c"
          stroke-width="2"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
      {/if}

      {#each chart.usedDots as dot (dot.key)}
        {#if activeKey === dot.key}
          <circle cx={dot.x} cy={dot.y} r="9" fill="#2f6da8" opacity="0.14" />
        {/if}
        <circle
          cx={dot.x}
          cy={dot.y}
          r={dot.latest ? 4 : 3}
          fill="#ffffff"
          stroke="#2f6da8"
          stroke-width="2"
        />
        <circle
          cx={dot.x}
          cy={dot.y}
          r="11"
          fill="transparent"
          class="cursor-pointer"
          role="img"
          aria-label={`${dot.name} · ${dot.value} · ${dot.when}`}
          data-chart-point={dot.key}
          onpointerenter={() => (activeKey = dot.key)}
          onpointerleave={() => {
            if (activeKey === dot.key) activeKey = null;
          }}
        />
      {/each}
      {#each chart.newDots as dot (dot.key)}
        {#if activeKey === dot.key}
          <circle cx={dot.x} cy={dot.y} r="9" fill="#c4281c" opacity="0.14" />
        {/if}
        <circle
          cx={dot.x}
          cy={dot.y}
          r={dot.latest ? 4 : 3}
          fill="#ffffff"
          stroke="#c4281c"
          stroke-width="2"
        />
        <circle
          cx={dot.x}
          cy={dot.y}
          r="11"
          fill="transparent"
          class="cursor-pointer"
          role="img"
          aria-label={`${dot.name} · ${dot.value} · ${dot.when}`}
          data-chart-point={dot.key}
          onpointerenter={() => (activeKey = dot.key)}
          onpointerleave={() => {
            if (activeKey === dot.key) activeKey = null;
          }}
        />
      {/each}
    </svg>

    {#if active && tooltip}
      <div
        class="pointer-events-none absolute z-20 -translate-x-1/2 rounded-stud border border-night/10 bg-night px-2.5 py-1.5 text-white shadow-crisp-sm"
        style={`left:${tooltip.left}%;top:${tooltip.top}%;transform:translate(-50%,${tooltip.below ? "10px" : "calc(-100% - 10px)"})`}
        role="status"
        aria-live="polite"
      >
        <p class="flex items-baseline gap-1.5 text-[0.7rem] font-semibold whitespace-nowrap">
          <span class={active.name === "New" ? "text-[#ff9b90]" : "text-[#9fc9ff]"}>
            {active.name}
          </span>
          <span class="price">{active.value}</span>
        </p>
        <p class="mt-0.5 text-[0.6rem] text-white/65 whitespace-nowrap">{active.when}</p>
      </div>
    {/if}
  </div>
{:else}
  <div class="flex h-32 items-center justify-center rounded-stud border border-dashed border-plate text-xs text-steel">
    No price trend yet — run Update price to collect a snapshot.
  </div>
{/if}
