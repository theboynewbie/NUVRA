<script lang="ts">
  interface Props {
    title: string;
    currentValue: string;
    subtitle?: string;
    points: number[];
    max?: number;
    unit?: string;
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
    unit = '%',
    strokeColor = '#0F766E',
    progressPercent = null,
    progressLabel = '',
  }: Props = $props();

  const gradId = $derived(
    `grad-${title.toLowerCase().replace(/[^a-z0-9]+/g, '-')}`
  );

  const coords = $derived.by(() => {
    if (!points.length) return [];
    const w = 520;
    const h = 160;
    const step = points.length > 1 ? w / (points.length - 1) : w;
    return points.map((val, idx) => {
      const clamped = Math.max(0, Math.min(max, val));
      const x = idx * step;
      const y = h - (clamped / max) * (h - 20) - 10;
      return { x: Number(x.toFixed(1)), y: Number(y.toFixed(1)) };
    });
  });

  const svgPoints = $derived(
    coords.map((p) => `${p.x},${p.y}`).join(' ')
  );

  const areaPoints = $derived(
    svgPoints ? `0,160 ${svgPoints} 520,160` : ''
  );

  const lastPoint = $derived(
    coords.length > 0 ? coords[coords.length - 1] : null
  );
</script>

<div class="rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs transition hover:shadow-sm dark:border-slate-800 dark:bg-[#11191D]">
  <div class="flex items-start justify-between gap-4">
    <div>
      <h3 class="text-base font-semibold text-slate-800 dark:text-slate-100">{title}</h3>
      {#if subtitle}
        <p class="mt-1 text-sm text-slate-500 dark:text-slate-400">{subtitle}</p>
      {/if}
    </div>
    <span class="font-mono text-3xl font-bold tabular-nums tracking-tight text-slate-900 dark:text-white">
      {currentValue}
    </span>
  </div>

  <div class="relative mt-5 h-48 w-full overflow-hidden">
    {#if points.length > 0}
      <div class="pointer-events-none absolute inset-y-0 left-0 flex flex-col justify-between py-1 text-[11px] font-mono text-slate-400 dark:text-slate-500">
        <span>{max}{unit}</span>
        <span>{Math.round(max / 2)}{unit}</span>
        <span>0{unit}</span>
      </div>
      <svg viewBox="0 0 520 160" class="h-full w-full pl-8" preserveAspectRatio="none" role="img" aria-label={title}>
        <defs>
          <linearGradient id={gradId} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stop-color={strokeColor} stop-opacity="0.24" />
            <stop offset="100%" stop-color={strokeColor} stop-opacity="0.0" />
          </linearGradient>
        </defs>
        <line x1="0" y1="40" x2="520" y2="40" stroke="currentColor" stroke-dasharray="4 4" class="text-slate-200/80 dark:text-slate-800" stroke-width="1" />
        <line x1="0" y1="80" x2="520" y2="80" stroke="currentColor" stroke-dasharray="4 4" class="text-slate-200/80 dark:text-slate-800" stroke-width="1" />
        <line x1="0" y1="120" x2="520" y2="120" stroke="currentColor" stroke-dasharray="4 4" class="text-slate-200/80 dark:text-slate-800" stroke-width="1" />
        <polygon points={areaPoints} fill={`url(#${gradId})`} />
        <polyline
          fill="none"
          stroke={strokeColor}
          stroke-width="2.5"
          stroke-linejoin="round"
          stroke-linecap="round"
          points={svgPoints}
        />
        {#if lastPoint}
          <circle cx={lastPoint.x} cy={lastPoint.y} r="5" fill={strokeColor} fill-opacity="0.22" />
          <circle cx={lastPoint.x} cy={lastPoint.y} r="3" fill={strokeColor} />
        {/if}
      </svg>
    {:else}
      <div class="flex h-full items-center justify-center text-sm text-slate-400">Waiting for telemetry...</div>
    {/if}
  </div>

  {#if progressPercent !== null}
    <div class="mt-5 border-t border-slate-200/80 pt-4 dark:border-slate-800">
      <div class="flex items-center justify-between text-sm">
        <span class="font-medium text-slate-600 dark:text-slate-300">Disk Usage</span>
        <span class="font-mono font-medium tabular-nums text-slate-800 dark:text-slate-100">{progressLabel}</span>
      </div>
      <div class="mt-2 h-2.5 w-full overflow-hidden rounded-full bg-slate-100 dark:bg-slate-800">
        <div
          class="h-full rounded-full bg-gradient-to-r from-teal-700 to-teal-500 transition-all"
          style={`width: ${Math.max(2, Math.min(100, progressPercent)).toFixed(1)}%`}
        ></div>
      </div>
    </div>
  {/if}
</div>
