<script lang="ts">
  interface Props {
    id?: string;
    value: string;
    required?: boolean;
    class?: string;
    ariaLabel?: string;
  }

  let {
    id = undefined,
    value = $bindable(''),
    required = false,
    class: extraClass = 'w-full rounded border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800',
    ariaLabel = undefined,
  }: Props = $props();

  let show = $state(false);
</script>

<div class="relative w-full">
  <input
    {id}
    type={show ? 'text' : 'password'}
    {required}
    bind:value
    aria-label={ariaLabel}
    class="{extraClass} pr-10"
  />
  <button
    type="button"
    onclick={() => (show = !show)}
    aria-label={show ? 'Hide password' : 'Show password'}
    title={show ? 'Hide password' : 'Show password'}
    class="absolute inset-y-0 right-0 flex items-center px-2.5 text-slate-400 hover:text-slate-600 dark:hover:text-slate-200"
  >
    {#if show}
      <svg xmlns="http://www.w3.org/2000/svg" class="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="M17.94 17.94A10.07 10.07 0 0 1 12 20c-7 0-11-8-11-8a18.45 18.45 0 0 1 5.06-5.94" />
        <path d="M9.9 4.24A9.12 9.12 0 0 1 12 4c7 0 11 8 11 8a18.5 18.5 0 0 1-2.16 3.19" />
        <line x1="1" y1="1" x2="23" y2="23" />
      </svg>
    {:else}
      <svg xmlns="http://www.w3.org/2000/svg" class="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="M1 12s4-8 11-8 11 8 11 8-4 8-11 8-11-8-11-8z" />
        <circle cx="12" cy="12" r="3" />
      </svg>
    {/if}
  </button>
</div>
