<script lang="ts">
  interface Props {
    title: string;
    currentValue: string;
    subtitle?: string;
    points: number[];
    max?: number;
    strokeColor?: string;
  }

  let { title, currentValue, subtitle = '', points, max = 100, strokeColor = '#0ea5e9' }: Props = $props();

  const svgPoints = $derived.by(() => {
    if (!points.length) return '';
    const w = 320;
    const h = 84;
    const step = points.length > 1 ? w / (points.length - 1) : w;
    return points
      .map((val, idx) => {
        const clamped = Math.max(0, Math.min(max, val));
        const x = idx * step;
        const y = h - (clamped / max) * (h - 8) - 4;
        return `${x.toFixed(1)},${y.toFixed(1)}`;
      })
      .join(' ');
  });

  const areaPoints = $derived.by(() => {
    if (!svgPoints) return '';
    return `0,84 ${svgPoints} 320,84`;
  });
</script>

<div class="rounded-lg border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900">
  <div class="flex items-baseline justify-between gap-2">
    <h3 class="text-sm font-medium text-slate-600 dark:text-slate-300">{title}</h3>
    <span class="text-lg font-semibold tabular-nums text-slate-900 dark:text-white">{currentValue}</span>
  </div>
  {#if subtitle}
    <p class="mt-0.5 text-xs text-slate-500 dark:text-slate-400">{subtitle}</p>
  {/if}
  <div class="mt-3 h-20 w-full overflow-hidden">
    {#if points.length > 0}
      <svg viewBox="0 0 320 84" class="h-full w-full" preserveAspectRatio="none" role="img" aria-label={title}>
        <polygon points={areaPoints} fill={strokeColor} fill-opacity="0.12" />
        <polyline
          fill="none"
          stroke={strokeColor}
          stroke-width="2"
          stroke-linejoin="round"
          stroke-linecap="round"
          points={svgPoints}
        />
      </svg>
    {:else}
      <div class="flex h-full items-center justify-center text-xs text-slate-400">Waiting for samples...</div>
    {/if}
  </div>
</div>
