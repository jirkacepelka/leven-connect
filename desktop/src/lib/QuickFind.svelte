<script lang="ts">
  import Dialog from '$lib/Dialog.svelte';
  import Icon from '$lib/Icon.svelte';
  import type { Contact, Activity } from '$lib/api';
  let {contacts, activities, open, onclose, useActivity, add, send}: {
    contacts: Contact[]; activities: Activity[]; onclose: () => void;
    open: (view: 'device'|'activity'|'settings', id?: string) => void;
    useActivity: (a: Activity) => void; add: () => void; send: () => void;
  } = $props();
  let query = $state('');
  let cursor = $state(0);
  const hits = $derived([
    ...contacts.map(c => ({name:c.name, detail:c.online ? 'Online' : 'Offline', icon:c.platform==='android'?'phone':'laptop', run:()=>open('device',c.id)})),
    {name:'Send files or text',detail:'Action',icon:'send',run:send},
    {name:'Add device',detail:'Action',icon:'plus',run:add},
    {name:'Activity',detail:'History',icon:'activity',run:()=>open('activity')},
    {name:'Settings',detail:'Preferences',icon:'settings',run:()=>open('settings')},
    ...activities.filter(a=>a.can_copy||a.path).map(a=>({name:a.title, detail:a.detail + (a.can_copy?' · Copy':' · Open'), icon:a.path?'file':'clipboard', run:()=>useActivity(a)}))
  ].filter(x => (x.name+' '+x.detail).toLowerCase().includes(query.trim().toLowerCase())).slice(0,8));
  function run(i: number) {
    const hit = hits[i];
    if (hit) { onclose(); hit.run(); }
  }
  function key(e: KeyboardEvent) {
    if (!hits.length) return;
    if (e.key === 'Enter') { e.preventDefault(); run(cursor); }
    if (['ArrowDown','ArrowUp'].includes(e.key)) {
      e.preventDefault();
      cursor = (cursor + (e.key === 'ArrowDown' ? 1 : -1) + hits.length) % hits.length;
      document.getElementById('hit'+cursor)?.scrollIntoView({block:'nearest'});
    }
  }
</script>

<Dialog title="Quick search" {onclose}>
  <input type="search" class="field" placeholder="Devices, actions or recent activity" aria-label="Search" bind:value={query}
    oninput={() => cursor=0} onkeydown={key} />
  <div class="hits">
    {#each hits as result,i}
      <button class:current={i===cursor} id={'hit'+i} onclick={()=>run(i)}>
        <Icon name={result.icon} size={16}/><span>{result.name}</span><small>{result.detail}</small>
      </button>
    {:else}<p>No matching devices, actions or activity.</p>{/each}
  </div>
  <div class="actions"><button class="btn btn-secondary" onclick={onclose}>Close</button></div>
</Dialog>

<style>
  .hits { margin-top:12px; max-height:48vh; overflow:auto }
  button.current, .hits button:hover { background:var(--hue-pale); color:var(--hue) }
  .hits button { display:flex; align-items:center; gap:12px; text-align:left; padding:12px; border-radius:8px; width:100% }
  span { flex:1 }
  small, span { white-space:nowrap; overflow:hidden; text-overflow:ellipsis }
  small { max-width:42%; color:var(--muted) }
</style>
