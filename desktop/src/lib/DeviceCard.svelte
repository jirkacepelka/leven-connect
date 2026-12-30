<script lang="ts">
  import { Battery, BatteryCharging, ChevronRight, MonitorPlay, Pin, PinOff } from 'lucide-svelte';
  import Mockup from '$lib/Mockup.svelte';
  import type { Contact } from '$lib/api';
  import { PLATFORM, hueFor, kindOf, ownerName } from '$lib/devices';
  let { c, over = false, onopen, pinned, togglePin, mirror }: {
    c: Contact; over?: boolean; onopen: () => void; pinned: boolean; togglePin: () => void; mirror: () => void;
  } = $props();
</script>

<article class:over class:offline={!c.online} data-device-id={c.id}>
  <button class="open-device" onclick={onopen} aria-label={'Open ' + c.name}>
    <span class="art"><Mockup kind={kindOf(c.platform,c.name)} platform={c.platform} hue={hueFor(c)} online={c.online} battery={c.battery} size={80} fit="height" maxWidth={88} /></span>
    <span class="description">
      <strong title={c.name}>{c.name}</strong>
      <span class="meta">{PLATFORM[c.platform] ?? c.platform} · {ownerName(c)}</span>
      <span class="state" class:live={c.online}><i></i>{c.online?'Online':'Offline'}
        {#if c.online && c.battery}<span class="battery">{#if c.battery[1]}<BatteryCharging size={16}/>{:else}<Battery size={16}/>{/if}{c.battery[0]}%</span>{/if}
      </span>
    </span>
    <ChevronRight size={16}/>
  </button>
  <div class="tools">
    {#if c.online && c.platform === 'android' && c.caps.includes('screen')}
      <button onclick={mirror} title="Mirror screen" aria-label={'Mirror ' + c.name}><MonitorPlay size={16}/></button>
    {/if}
    <button class:pinned aria-pressed={pinned} title={pinned?'Unpin device':'Pin device'} aria-label={'Pin '+c.name} onclick={togglePin}>
      {#if pinned}<PinOff size={15}/>{:else}<Pin size={15}/>{/if}
    </button>
  </div>
  {#if over}<div class="drop">Send to {c.name}</div>{/if}
</article>

<style>
  article { position:relative; border-radius:14px; background:var(--surface); min-width:0; box-shadow:0 0 0 1px var(--rule); transition:box-shadow .16s }
  article:hover,article.over { box-shadow:0 0 0 1.5px var(--on) }
  .open-device { display:flex; text-align:left; align-items:center; gap:14px; width:100%; min-height:114px; padding:16px; border-radius:inherit }
  .open-device :global(> svg) { color:var(--faint); margin-top:42px }
  .art { width:90px; display:grid; place-items:center; flex:none }
  .offline .art { opacity:.55 }
  .description { flex:1; display:grid; min-width:0; gap:3px }
  strong,.meta { overflow:hidden; text-overflow:ellipsis; white-space:nowrap; padding-right:34px }
  strong { font-weight:500; font-size:16px; line-height:22px }
  article:has(.tools button + button) strong { padding-right:62px }
  .meta,.state,.battery { color:var(--muted); font-size:12px }
  .state,.battery { display:flex; align-items:center; gap:6px; white-space:nowrap }
  .state { margin-top:5px }
  .state i { background:var(--faint); height:7px; width:7px; border-radius:50% }
  .state.live { color:var(--hue) }
  .live i { background:var(--on) }
  .battery { margin-left:6px }
  .tools { position:absolute; z-index:1; top:10px; right:10px; display:flex; gap:2px }
  .tools button { color:var(--faint); width:30px; height:30px; display:grid; place-items:center; border-radius:8px }
  .tools button:hover,.tools .pinned { color:var(--hue); background:var(--hue-pale) }
  .drop { position:absolute; inset:0; border-radius:inherit; display:grid; place-items:center; background:var(--hue-pale); font-weight:500 }
  @container (max-width:680px) { .art { width:72px; transform:scale(.8) } .open-device { gap:10px; padding:12px; min-height:104px } }
</style>