<script lang="ts">
  import { FolderOpen, Forward, FileText, Clipboard, Link2, Activity, Bell, AlertCircle, Image as Photo } from 'lucide-svelte';
  import type { Activity as Entry } from '$lib/api';
  let { items, now, useActivity, onReveal, empty }: {
    items: Entry[]; now: number; useActivity: (a: Entry, resend?: boolean) => void;
    onReveal: (path: string) => void; empty: string;
  } = $props();
  function ago(ts: number) {
    const mins = Math.round((now - ts) / 60000);
    if (mins < 1) return 'Just now';
    if (mins < 60) return mins + ' min ago';
    if (mins < 1440) return Math.floor(mins / 60) + ' h ago';
    return new Date(ts).toLocaleDateString();
  }
  const glyph = (a: Entry) => !a.ok ? AlertCircle : a.kind === 'file'
    ? /\.(jpg|jpeg|png|webp|gif|heic)$/i.test(a.path ?? a.title) ? Photo : FileText
    : a.kind === 'clipboard' ? Clipboard : a.kind === 'link' ? Link2
    : a.kind === 'notification' ? Bell : Activity;
</script>

<div class="feed">
  {#each items as item (item.id)}
    {@const Glyph = glyph(item)}
    <div class="entry">
      <button class="summary" disabled={!item.path && !item.can_copy} onclick={() => useActivity(item)}
        title={item.path ?? (item.can_copy ? 'Copy to clipboard' : item.detail)}>
        <span class="symbol" class:issue={!item.ok} class:file={item.kind === 'file'}><Glyph size={18}/></span>
        <span class="words"><strong>{item.title}</strong><small>{item.detail}</small></span>
      </button>
      {#if item.path || item.can_copy}
        <button class="action" onclick={() => useActivity(item, true)} title="Send again" aria-label="Send again"><Forward size={17}/></button>
      {/if}
      {#if item.path}
        <button class="action" onclick={() => onReveal(item.path!)} title="Show in folder" aria-label="Show in folder"><FolderOpen size={17}/></button>
      {/if}
      <time title={new Date(item.ts).toLocaleString()}>{ago(item.ts)}</time>
    </div>
  {:else}
    <p>{empty}</p>
  {/each}
</div>

<style>
  .feed { background:var(--surface); padding:0 16px; border-radius:14px; box-shadow:0 0 0 1px var(--rule) }
  .entry,.summary,.action,.symbol { display:flex; align-items:center; min-width:0 }
  .entry { gap:4px; padding:10px 0 }
  .entry + .entry { border-top:1px solid var(--rule) }
  .summary { text-align:left; flex:1; gap:12px; padding:2px 0 }
  .summary:disabled { opacity:1; cursor:default }
  .summary:enabled:hover strong { color:var(--hue); text-decoration:underline }
  .words { display:grid; min-width:0; gap:2px }
  small,strong { overflow:hidden; text-overflow:ellipsis; white-space:nowrap }
  strong { font-weight:500; font-size:13px }
  small,time { color:var(--muted); font-size:12px }
  time { min-width:84px; text-align:right; font-variant-numeric:tabular-nums }
  .action,.symbol { width:34px; height:34px; justify-content:center; border-radius:10px; color:var(--muted); flex:none }
  .symbol { background:var(--raised) }
  .file,.action:hover { color:var(--hue); background:var(--hue-pale) }
  .symbol.issue {color:var(--negative)}
  p { color:var(--muted); margin:0; padding:18px 0; font-size:13px }
</style>
