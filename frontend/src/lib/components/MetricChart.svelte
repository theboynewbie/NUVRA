<script lang="ts">
  interface Props {
    title: string;
    currentValue: string;
    subtitle?: string;
    points: number[];
    max?: number;
    strokeColor?: string;
    progressPercent?: number | null;
    progressLabel?: string;
  }

  let {
    title,
    currentValue,
    subtitle = '',
    points,
    max = 100,
    strokeColor = '#0F766E',
    progressPercent = null,
    progressLabel = '',
  }: Props = $props();

  const svgPoints = $derived.by(() => {
    if (!points.length) return '';
    const w = 440;
    const h = 110;
    const step = points.length > 1 ? w / (points.length - 1) : w;
    return points
      .map((val, idx) => {
        const clamped = Math.max(0, Math.min(max, val));
        const x = idx * step;
        const y = h - (clamped / max) * (h - 14) - 6;
        return `${x.toFixed(1)},${y.toFixed(1)}`;
      })
      .join(' ');
  });

  const areaPoints = $derived.by(() => {
    if (!svgPoints) return '';
    return `0,110 ${svgPoints} 440,110`;
  });
</script>

<div class="rounded-xl border border-[#E2E8E9] bg-white p-5 dark:border-slate-800 dark:bg-[#11191D]">
  <div class="flex items-start justify-between gap-3">
    <div>
      <h3 class="text-sm font-medium text-slate-600 dark:text-slate-300">{title}</h3>
      {#if subtitle}
        <p class="mt-0.5 text-xs text-slate-500 dark:text-slate-400">{subtitle}</p>
      {/if}
    </div>
    <span class="font-mono text-xl font-semibold tabular-nums tracking-tight text-slate-900 dark:text-white">
      {currentValue}
    </span>
  </div>

  <div class="mt-4 h-28 w-full overflow-hidden">
    {#if points.length > 0}
      <svg viewBox="0 0 440 110" class="h-full w-full" preserveAspectRatio="none" role="img" aria-label={title}>
        <line x1="0" y1="27" x2="440" y2="27" stroke="currentColor" class="text-slate-100 dark:text-slate-800" stroke-width="1" />
        <line x1="0" y1="55" x2="440" y2="55" stroke="currentColor" class="text-slate-100 dark:text-slate-800" stroke-width="1" />
        <line x1="0" y1="83" x2="440" y2="83" stroke="currentColor" class="text-slate-100 dark:text-slate-800" stroke-width="1" />
        <polygon points={areaPoints} fill={strokeColor} fill-opacity="0.10" />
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
      <div class="flex h-full items-center justify-center text-xs text-slate-400">Waiting for telemetry...</div>
    {/if}
  </div>

  {#if progressPercent !== null}
    <div class="mt-4 border-t border-[#E2E8E9] pt-3 dark:border-slate-800">
      <div class="flex items-center justify-between text-xs">
        <span class="font-medium text-slate-600 dark:text-slate-300">Disk Usage</span>
        <span class="font-mono tabular-nums text-slate-700 dark:text-slate-200">{progressLabel}</span>
      </div>
      <div class="mt-1.5 h-2 w-full overflow-hidden rounded-full bg-slate-100 dark:bg-slate-800">
        <div
          class="h-full rounded-full bg-teal-700 transition-all dark:bg-teal-500"
          style={`width: ${Math.max(2, Math.min(100, progressPercent)).toFixed(1)}%`}
        ></div>
      </div>
    </div>
  {/if}
</div>
