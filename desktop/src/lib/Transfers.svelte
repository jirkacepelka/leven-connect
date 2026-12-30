<script lang="ts">
  import { onMount } from 'svelte';
  import { listen } from '@tauri-apps/api/event';
  import { api, type Transfer } from './api';
  import { size } from './devices';

  let { refresh }: { refresh: () => void } = $props();
  let active = $state<Record<number, Transfer & { start: number; speed: number }>>({});
  onMount(() => {
    const off = listen<Transfer>('transfer', ({ payload: t }) => {
      if (t.finished) {
        delete active[t.id];
        setTimeout(refresh, 200);
        return;
      }
      const prev = active[t.id];
      const now = performance.now();
      const start = prev && !prev.waiting ? prev.start : now;
      const speed = 1000 * t.bytes / Math.max(100, now - start);
      active[t.id] = { ...t, start, speed };
    });
    return () => { off.then((fn) => fn()).catch(() => {}); };
  });
</script>

{#if Object.keys(active).length}
  <section class="transfers card" aria-label="Transfers">
    {#each Object.values(active) as t (t.id)}
      <div class="row">
        <div class="grow">
          <div class="name">{t.outgoing ? 'Sending' : 'Receiving'} {t.name}</div>
          {#if t.waiting}
            <div class="sub">Waiting for acceptance…</div>
          {:else}
            <progress aria-label={t.name} max={t.size || 1} value={t.bytes}></progress>
            <div class="num sub">{Math.floor(100 * t.bytes / (t.size || 1))}% · {size(t.speed)}/s
              {#if t.speed > 0} · {Math.ceil((t.size - t.bytes)/t.speed)}s left{/if}
            </div>
          {/if}
        </div>
        <button class="link" onclick={() => api.cancel(t.id)}>Cancel</button>
      </div>
    {/each}
  </section>
{/if}

<style>
  .transfers { position: fixed; right: 24px; bottom: 24px; width: min(390px, 90vw); z-index: 70;
    box-shadow: var(--float); max-height: 36vh; overflow: auto; }
  .name { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  progress { accent-color: var(--primary); width: 100%; height: 6px; }
</style>
