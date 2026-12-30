<script lang="ts">
  import { tick } from 'svelte';
  import Icon from '$lib/Icon.svelte';
  import ShelfGrid from '$lib/ShelfGrid.svelte';
  import SendPanel from '$lib/SendPanel.svelte';
  import Dialog from '$lib/Dialog.svelte';
  import { on } from '$lib/prefs.svelte';
  import DeviceCard from '$lib/DeviceCard.svelte';
  import type { Activity, Contact, Household, LsPeer } from '$lib/api';

  let {
    contacts,
    household,
    activities,
    nearby,
    dragging,
    overId,
    now,
    drop = null,
    say,
    onOpenDevice,
    onAdd,
    onShowActivity,
    onlistenDrop,
    useActivity,
    onReveal,
    onRefresh
  }: {
    contacts: Contact[];
    household: Household | null;
    activities: Activity[];
    nearby: LsPeer[];
    dragging: boolean;
    overId: string | null;
    now: number;
    /** Files dropped on the Send or Shelf button: open it and put them there. */
    drop?: { panel: 'send' | 'shelf'; paths: string[]; n: number } | null;
    say: (t: string, err?: boolean) => void;
    onOpenDevice: (id: string) => void;
    onAdd: () => void;
    onShowActivity: () => void;
    onlistenDrop: (h: ((paths: string[]) => void) | null) => void;
    useActivity: (a: Activity, resend?: boolean) => void;
    onReveal: (path: string) => void;
    onRefresh: () => void;
  } = $props();

  // Shelf and Send open as popups.
  let panel = $state<'shelf' | 'send' | null>(null);
  let handler: ((paths: string[]) => void) | null = null;
  const listen = (h: ((paths: string[]) => void) | null) => {
    handler = h;
    onlistenDrop(h);
  };
  let lastDrop = 0;
  $effect(() => {
    if (!drop || drop.n === lastDrop) return;
    lastDrop = drop.n;
    const { panel: p, paths } = drop;
    panel = p;
    tick().then(() => handler?.(paths));
  });

  // Filter the devices: everything, mine, online, or one person's.
  let filter = $state('all');
  const people = $derived([...new Set(contacts.filter((c) => !c.mine && c.user_name).map((c) => c.user_name!))]);
  const shown = $derived(
    contacts.filter((c) =>
      filter === 'all' ? true : filter === 'mine' ? c.mine : filter === 'online' ? c.online : c.user_name === filter
    )
  );
  const online = $derived(contacts.filter((c) => c.online).length);
  const away = $derived(contacts.filter((c) => !c.online).map((c) => c.name));

  function ago(ts: number) {
    const s = Math.max(0, Math.round((now - ts) / 1000));
    if (s < 45) return 'just now';
    const m = Math.round(s / 60);
    if (m < 60) return `${m} min ago`;
    const h = Math.round(m / 60);
    if (h < 24) return `${h} h ago`;
    return new Date(ts).toLocaleDateString();
  }
  const activityIcon = (k: string) =>
    ({ clipboard: 'clipboard', file: 'file', ring: 'bell', notification: 'bell', pair: 'link', link: 'globe', shelf: 'shelf', sms: 'clipboard', call: 'call' } as Record<string, string>)[k] ?? 'activity';
</script>

<div class="title-row">
  <div>
    <h1>Home</h1>
    <div class="finding num">
      {#if !contacts.length}Local Connect{:else if !away.length}{contacts.length === 1 ? 'Your device is' : `All ${contacts.length} devices are`} connected{:else}{online} of {contacts.length} devices online · {away.slice(0, 2).join(', ')}{away.length > 2 ? ` and ${away.length - 2} more` : ''} offline{/if}
    </div>
  </div>
  <div class="actions">
    {#if on('show_shelf')}<button class="btn btn-secondary" data-drop-panel="shelf" class:over={dragging && overId === 'panel:shelf'} onclick={() => (panel = 'shelf')}><Icon name="shelf" size={15} /> Shelf</button>{/if}
    {#if on('show_send')}<button class="btn btn-primary" data-drop-panel="send" class:over={dragging && overId === 'panel:send'} onclick={() => (panel = 'send')}><Icon name="upload" size={15} /> Send</button>{/if}
    {#if contacts.length}<button class="btn btn-secondary" onclick={onAdd}><Icon name="plus" size={15} /> Add device</button>{/if}
  </div>
</div>

{#if panel === 'shelf'}
  <Dialog wide title="Your shelf" onclose={() => (panel = null)}>
    <ShelfGrid {household} {dragging} {say} onlistenDrop={listen} />
    <div class="actions"><button class="btn btn-secondary" onclick={() => (panel = null)}>Close</button></div>
  </Dialog>
{:else if panel === 'send'}
  <SendPanel {contacts} {nearby} {dragging} {say} refresh={onRefresh} onlistenDrop={listen} onclose={() => (panel = null)} />
{/if}

<section aria-labelledby="h-dev" class="block">
  <div class="head">
    <h2 id="h-dev">Devices</h2>
    {#if contacts.length > 1}
      <div class="chips" role="group" aria-label="Filter devices">
        <button class="chip" class:on={filter === 'all'} aria-pressed={filter === 'all'} onclick={() => (filter = 'all')}>All</button>
        <button class="chip" class:on={filter === 'mine'} aria-pressed={filter === 'mine'} onclick={() => (filter = 'mine')}>Mine</button>
        {#each people as p}
          <button class="chip" class:on={filter === p} aria-pressed={filter === p} onclick={() => (filter = p)}>{p}</button>
        {/each}
        <button class="chip" class:on={filter === 'online'} aria-pressed={filter === 'online'} onclick={() => (filter = 'online')}>Online</button>
      </div>
    {/if}
  </div>
  {#if contacts.length === 0}
    <div class="first-pair">
      <svg viewBox="0 0 196 104" width="196" height="104" fill="none" aria-hidden="true">
        <g stroke="currentColor" stroke-width="2.4" stroke-linejoin="round" stroke-linecap="round">
          <rect x="18" y="16" width="102" height="68" rx="7" fill="var(--surface)"/>
          <path d="M7 84h124l-5 7H12z" fill="var(--surface)"/>
          <path d="M49 42v16q0 6 6 6h16" stroke-width="4"/><circle cx="49" cy="42" r="4" fill="currentColor"/><circle cx="71" cy="64" r="4" fill="currentColor"/>
          <rect x="143" y="29" width="41" height="67" rx="7" fill="var(--surface)"/>
          <path d="M159 36h9m-8 53h7"/>
          <path d="M85 54h72" stroke-dasharray="2 7"/>
          <circle cx="120" cy="54" r="13" fill="var(--primary)" stroke="var(--primary)"/>
          <path d="M114 51h12l-3-3m3 9h-12l3 3" stroke="#fff" stroke-width="1.6"/>
        </g>
      </svg>
      <div>
        <h2>Connect your first device</h2>
        <p>{household ? 'Use an invitation to add a phone or computer.' : 'Pair directly with a code or join your household server.'}</p>
        <button class="btn btn-primary" onclick={onAdd}><Icon name="plus" size={16}/> Add device</button>
      </div>
    </div>
  {:else}
    <div class="devgrid">
      {#each shown as c (c.id)}
        <DeviceCard {c} over={dragging && overId === c.id} onopen={() => onOpenDevice(c.id)} />
      {:else}
        <div class="sub">No devices match this filter.</div>
      {/each}
    </div>
    {#if dragging}<div class="sub hint">Drop files on a device to send them right away.</div>{/if}
  {/if}
</section>

{#if on('show_activity')}
<section aria-labelledby="h-act" class="block">
  <div class="head">
    <h2 id="h-act">Activity</h2>
    {#if activities.length > 0}<button class="link" onclick={onShowActivity}>Show all</button>{/if}
  </div>
  <div class="list">
    {#each activities.slice(0, 6) as a, n (a.id)}
      <div class="row" class:first={n === 0}>
        <Icon name={a.ok ? activityIcon(a.kind) : 'alert'} size={18} />
        <button class="grow history-item" disabled={!a.path && !a.can_copy} onclick={() => useActivity(a)}>
          <span class="name">{a.title}</span><span class="sub">{a.detail}</span>
        </button>
        {#if a.path || a.can_copy}<button class="link" onclick={() => useActivity(a,true)}>Send again</button>{/if}
        {#if a.path}<button class="link" onclick={() => onReveal(a.path!)}>Show</button>{/if}
        <span class="sub num">{ago(a.ts)}</span>
      </div>
    {:else}
      <div class="empty-line" style="border-top:0;padding-left:0">Nothing yet. Things you send and receive show up here.</div>
    {/each}
  </div>
</section>
{/if}

<style>
  .block {
    margin-bottom: 32px;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 16px;
    margin-bottom: 16px;
    flex-wrap: wrap;
  }
  .first-pair { display:flex; flex-wrap:wrap; align-items:center; justify-content:center; gap:32px; border-radius:8px; background:var(--hue-pale); padding:32px 24px; }
  .first-pair svg { color:var(--hue); }
  .first-pair p { margin:8px 0 16px; max-width:320px; color:var(--muted); }
  .head h2, .first-pair h2 {
    margin: 0;
    font-size: 18px;
    font-weight: 500;
  }
  .list {
    background:var(--surface); border:1px solid var(--rule); border-radius:8px; padding:0 16px;
  }
  .list :global(.row) {
    padding-left: 0;
    padding-right: 0;
  }
  .list :global(.row.first) {
    border-top: 0;
  }
  .head .link {
    margin-left: auto;
  }
  .chips {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    margin-left: auto;
  }
  .chip {
    height: 32px;
    padding: 0 11px;
    border-radius: 8px;
    box-shadow: inset 0 0 0 1px var(--control);
    background: var(--surface);
    font-size: 13px;
  }
  .chip.on {
    background: var(--primary);
    color: var(--primary-ink);
    box-shadow: none;
  }
  .devgrid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(190px, 1fr));
    gap: 14px;
  }
  .actions :global(.btn.over) {
    box-shadow: 0 0 0 2px var(--hue);
  }
  .hint {
    margin-top: 8px;
  }
  .row.first {
    border-top: 0;
  }
</style>
