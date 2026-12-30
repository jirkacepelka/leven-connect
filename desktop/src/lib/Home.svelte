<script lang="ts">
  import { QrCode, Plus, FolderOpen, ClipboardPaste, ArrowRight } from 'lucide-svelte';
  import ActivityList from '$lib/ActivityList.svelte';
  import { api, errText, type Draft } from '$lib/api';
  import { on } from '$lib/prefs.svelte';
  import DeviceCard from '$lib/DeviceCard.svelte';
  import type { Activity, Contact } from '$lib/api';

  let {
    contacts,
    activities,
    dragging, overId, now, send, say,
    onGuest, guestTime, onOpenDevice,
    onAdd,
    onShowActivity,
    useActivity,
    onReveal,
  }: {
    contacts: Contact[];
    activities: Activity[];
    dragging: boolean; overId: string | null; now: number; send: (draft: Draft) => void;
    say: (t: string, err?: boolean) => void;
    onGuest: () => void; guestTime: string;
    onOpenDevice: (id: string) => void;
    onAdd: () => void;
    onShowActivity: () => void;
    useActivity: (a: Activity, resend?: boolean) => void;
    onReveal: (path: string) => void;
  } = $props();

  // Filter the devices: everything, mine, online, or one person's.
  let filter = $state('all');
  const people = $derived([...new Set(contacts.filter((c) => !c.mine && c.user_name).map((c) => c.user_name!))]);
  const shown = $derived(
    contacts.filter((c) =>
      filter === 'all' ? true : filter === 'mine' ? c.mine : filter === 'online' ? c.online : 'person:' + c.user_name === filter
    )
  );
  const online = $derived(contacts.filter((c) => c.online).length);


  let pins = $state<string[]>([]);
  try {
    const saved = JSON.parse(localStorage.getItem('leven-pins') ?? '[]');
    if (Array.isArray(saved)) pins = saved.filter(x => typeof x === 'string');
  } catch { /* Storage is optional. */ }
  function togglePin(id: string) {
    pins = pins.includes(id) ? pins.filter(x => x !== id) : [id, ...pins];
    try { localStorage.setItem('leven-pins', JSON.stringify(pins)); } catch { say('Pinned for this session only'); }
  }
  const rank = (c: Contact) => (pins.includes(c.id) ? 2 : 0) + Number(c.online);
  const ordered = $derived([...shown].sort((a,b) => rank(b) - rank(a)));
  let expanded = $state(false);
  async function pick() {
    try {
      const paths = await api.pickFiles();
      if (paths.length) send({paths});
    } catch (e) { say(errText(e), true); }
  }
</script>

<div class="workspace">
  <header>
    <div><h1>{contacts.length ? 'Devices' : 'Welcome to Leven Connect'}</h1>
      {#if contacts.length}<span class="status">{online} of {contacts.length} online</span>{/if}
    </div>
    <div class="actions">
      <button class="btn" class:btn-secondary={!guestTime} class:btn-primary={!!guestTime} onclick={onGuest}><QrCode size={16}/> {guestTime ? 'Guest link · ' + guestTime : 'Receive via QR'}</button>
      {#if contacts.length}<button class="btn btn-secondary" onclick={onAdd}><Plus size={16}/> Add device</button>{/if}
    </div>
  </header>

  {#if on('show_send') || !contacts.length}
    <section class="send-zone" data-drop-panel={on('show_send') ? 'send' : undefined} class:over={dragging && overId === 'panel:send'}>
      <div class="copy">
        {#if !contacts.length}
          <h2>Connect your first device</h2>
          <p>Pair a phone or computer using a QR code or an invitation.</p>
          <button class="btn btn-primary" onclick={onAdd}><Plus size={16}/> Add device</button>
          {#if on('show_send')}<button class="btn subtle" onclick={() => send({})}>Send nearby</button>{/if}
        {:else}
          <h2>{dragging ? 'Drop here to choose a recipient' : 'Quick send'}</h2>
          <p>Drop files here or choose what to send.</p>
          <button class="btn btn-primary" onclick={pick}><FolderOpen size={16}/> Choose files</button>
          <button class="btn subtle" onclick={() => send({})}><ClipboardPaste size={16}/> Text or link</button>
        {/if}
      </div>
      <svg class="flight" viewBox="0 0 310 150" fill="none" aria-hidden="true">
        <defs>
          <linearGradient id="wing" x1="0" x2=".8" y1="0" y2="1"><stop stop-color="#f6fff9"/><stop offset="1" stop-color="#9bdfbe"/></linearGradient>
          <linearGradient id="fold" x1=".2" y1=".9" x2=".9" y2=".2"><stop stop-color="#12825a"/><stop offset="1" stop-color="#46c98a"/></linearGradient>
        </defs>
        <circle cx="207" cy="94" r="115" fill="#6cc99a" opacity=".12"/>
        <circle cx="207" cy="94" r="89" stroke="#50a87d" opacity=".28"/>
        <path d="M3 120C53 149 130 134 107 99C88 70 52 117 117 111Q142 108 163 87" stroke="currentColor" opacity=".65" stroke-width="2" stroke-linecap="round" stroke-dasharray="3 7"/>
        <path d="M111 48L270 20L179 95L155 60Z" fill="url(#wing)"/>
        <path d="M155 60L270 20L163 107Z" fill="#0c6140"/>
        <path d="M163 107L176 71L270 20Z" fill="#45ad7e"/>
        <path d="M176 71L270 20L218 128Z" fill="url(#fold)"/>
        <path d="M111 48L270 20L176 71L218 128" stroke="#d4fbe4" stroke-linejoin="round"/>
        <path d="M279 98h14m-7-7v14M86 29h10m-5-5v10" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>
      </svg>
    </section>
  {/if}

  {#if contacts.length}
    <section>
      <div class="heading">
        <h2>Your devices</h2>
        {#if contacts.length > 1}
          <select aria-label="Filter devices" bind:value={filter} onchange={() => expanded=false}>
            <option value="all">All devices</option>
            <option value="mine">My devices</option>
            <option value="online">Online</option>
            {#each people as person}<option value={'person:' + person}>{person}</option>{/each}
          </select>
        {/if}
      </div>
      <div class="grid">
        {#each ordered.slice(0,expanded ? ordered.length : 4) as c (c.id)}
          <DeviceCard {c} pinned={pins.includes(c.id)} togglePin={()=>togglePin(c.id)}
            mirror={()=>api.openScreen(c.id,c.name).catch(e=>say(errText(e),true))}
            over={dragging && overId===c.id} onopen={()=>onOpenDevice(c.id)}/>
        {:else}
          <button class="link" onclick={()=>filter='all'}>No matches · Reset filter</button>
        {/each}
      </div>
      {#if ordered.length > 4}
        <button class="more" onclick={() => expanded=!expanded}>{expanded ? 'Show fewer' : 'View all ' + ordered.length + ' devices'}</button>
      {/if}
    </section>
  {/if}

  {#if on('show_activity') && (contacts.length || activities.length)}
    <section>
      <div class="heading"><h2>Recent activity</h2><button class="more" onclick={onShowActivity}>View all <ArrowRight size={14}/></button></div>
      <ActivityList items={activities.slice(0,4)} {now} {useActivity} {onReveal} empty="Your transfers will appear here."/>
    </section>
  {/if}
</div>

<style>
  .workspace { container-type:inline-size; display:grid; gap:24px; grid-template-columns:minmax(0,1fr) }
  header,.heading,header div,.more { display:flex; align-items:center; gap:12px }
  header,.heading { justify-content:space-between }
  header,.actions { flex-wrap:wrap }
  h1,h2,p { margin:0 }
  h1 { font-size:27px; line-height:36px; letter-spacing:-.04em; font-weight:500 }
  h2 { font-size:17px; line-height:24px; font-weight:500; letter-spacing:-.025em }
  .status { color:var(--muted); font-size:13px }
  .heading { margin-bottom:12px; min-height:32px }
  .send-zone { position:relative; border-radius:16px; overflow:hidden; background:linear-gradient(112deg,color-mix(in srgb,var(--hue-pale) 65%,var(--surface)),var(--hue-pale)); color:var(--hue); min-height:148px; display:flex; align-items:center }
  .send-zone.over { outline:2px dashed var(--on); outline-offset:-4px }
  .copy { padding:20px 24px; z-index:1; position:relative; max-width:64% }
  .send-zone h2 { font-size:21px; line-height:28px; color:var(--text) }
  p { color:var(--muted); font-size:13px; padding:4px 0 16px }
  .subtle { background:var(--surface); color:var(--text); margin-left:6px }
  .subtle:hover { box-shadow:inset 0 0 0 1px var(--on) }
  .flight { position:absolute; right:0; height:100%; width:40%; pointer-events:none }
  .grid { display:grid; gap:12px; grid-template-columns:repeat(2,minmax(0,1fr)) }
  .more,select { color:var(--hue); font-size:13px; font-weight:500; background:transparent; padding:6px 0; cursor:pointer; border:0 }
  .more { gap:6px }
  .more:hover { text-decoration:underline }
  option { color:var(--text); background:var(--surface) }
  @container (max-width:640px) { .grid { grid-template-columns:1fr } .copy { padding:18px; max-width:76% } .flight { width:32% } }
  @container (max-width:495px) { .flight,.status { display:none } .copy { max-width:100% } .subtle { margin:6px 0 0 } }
</style>