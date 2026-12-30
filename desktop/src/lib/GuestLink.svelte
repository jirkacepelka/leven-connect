<script lang="ts">
  import { onMount } from 'svelte';
  import { Copy, QrCode } from 'lucide-svelte';
  import Dialog from '$lib/Dialog.svelte';
  import Qr from '$lib/Qr.svelte';
  import { api, errText } from '$lib/api';

  let {open = $bindable(), timer = $bindable(), say}: {
    open: boolean; timer:string; say:(message:string, err?:boolean) => void
  } = $props();
  let minutes = $state(10);
  let link = $state('');
  let busy = $state(false);
  let error = $state('');
  let ends = 0;

  function tick() {
    const left = Math.max(0, Math.ceil((ends - Date.now()) / 1000));
    timer = left ? Math.floor(left / 60) + ':' + String(left % 60).padStart(2,'0') : '';
    if (!left && link && !busy) {
      link = '';
      if (open) error = 'Link expired. Create a new one to receive more items.';
    }
  }

  async function change(action:'start'|'stop'|'status') {
    if (busy) return;
    busy = true;
    error = '';
    try {
      const result = await api.guest(action, minutes * 60);
      ends = Date.now() + (result?.seconds ?? 0) * 1000;
      link = result?.url ?? '';
      tick();
      if (action === 'stop') say('Guest link closed');
    } catch (e) { error = errText(e); }
    finally { busy = false; }
  }

  onMount(() => {
    change('status');
    const handle = setInterval(tick, 500);
    return () => clearInterval(handle);
  });
  async function copy() {
    try { await navigator.clipboard.writeText(link); say('Guest link copied'); }
    catch { error = 'Select and copy the link above.'; }
  }
</script>

{#if open}
  <Dialog title="Receive from a guest" onclose={() => open = false}>
    {#if link}
      <div class="code">
        <Qr text={link} size={208}/>
        <strong>Open for {timer}</strong>
        <p>Scan with a camera on the same Wi-Fi. You approve each request.</p>
      </div>
      <div class="codebox">{link}</div>
    {:else}
      <p class="lead">Anyone on this Wi-Fi with your link can send files up to 64 MiB, text or links from a browser. You approve each request.</p>
      <p>Link duration</p>
      <div class="seg">
        {#each [5,10,30,60] as m}
          <button class:on={minutes === m} aria-pressed={minutes === m} onclick={() => minutes = m}>{m} min</button>
        {/each}
      </div>
    {/if}
    <p class="note">Keep Leven Connect running. Use trusted networks only. Local HTTP is unencrypted.</p>
    {#if error}<p role="alert">{error}</p>{/if}
    <div class="buttons">
      <button class="btn" onclick={() => open = false}>{link ? 'Hide' : 'Cancel'}</button>
      {#if link}
        <button class="btn btn-secondary" disabled={busy} onclick={() => change('stop')}>Stop link</button>
        <button class="btn btn-primary" onclick={copy}><Copy size={15}/> Copy link</button>
      {:else}
        <button class="btn btn-primary" disabled={busy} onclick={() => change('start')}><QrCode size={16}/> Create link</button>
      {/if}
    </div>
  </Dialog>
{/if}

<style>
  p { line-height:1.55; margin:10px 0 }
  .code { display:grid; justify-items:center; text-align:center }
  strong { display:block; font-size:20px; font-variant-numeric:tabular-nums; color:var(--hue); margin:12px auto }
  .note { font-size:13px; color:var(--muted) }
  .buttons { display:flex; justify-content:flex-end; align-items:center; gap:8px; margin-top:20px; flex-wrap:wrap }
  .buttons button:first-child { margin-right:auto }
</style>
