<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import Dialog from '$lib/Dialog.svelte';
  import Icon from '$lib/Icon.svelte';
  import plans from '../../../product/connection-plans.json';
  import Qr from '$lib/Qr.svelte';
  import { api, errText } from '$lib/api';

  let {
    start,
    pairedCount,
    say,
    onclose,
    ondone
  }: {
    start: 'options' | 'server' | 'show' | 'enter';
    pairedCount: number;
    say: (t: string, err?: boolean) => void;
    onclose: () => void;
    ondone: () => void;
  } = $props();

  let tab = $state<'options' | 'server' | 'show' | 'enter'>('options');
  let serverCode = $state('');
  let yourName = $state('');
  let enteredCode = $state('');
  let myCode = $state('');
  let loading = $state(false);
  let copied = $state(false);
  let working = $state(false);
  const startCount = untrack(() => pairedCount);

  async function setTab(t: 'options' | 'server' | 'show' | 'enter') {
    tab = t;
    if (t === 'show' && !myCode) {
      loading = true;
      try {
        myCode = await api.pairingCode();
      } catch (e) {
        say(errText(e), true);
      } finally {
        loading = false;
      }
    }
  }
  onMount(() => {
    setTab(start);
  });

  // The other device paired with our code: nothing more to do here.
  $effect(() => {
    if (tab === 'show' && pairedCount > startCount) {
      say('Device paired');
      ondone();
    }
  });

  async function join() {
    if (!serverCode.trim() || working) return;
    working = true;
    try {
      const name = await api.join(serverCode.trim(), yourName.trim() || null);
      say(`Joined ${name}`);
      ondone();
    } catch (e) {
      say(errText(e), true);
    } finally {
      working = false;
    }
  }
  async function pair() {
    if (!enteredCode.trim() || working) return;
    working = true;
    try {
      const name = await api.pair(enteredCode.trim());
      say(`Paired with ${name}`);
      ondone();
    } catch (e) {
      say(errText(e), true);
    } finally {
      working = false;
    }
  }
  async function copy() {
    try {
      await navigator.clipboard.writeText(myCode);
      copied = true;
      setTimeout(() => (copied = false), 1600);
    } catch {
      say('Could not copy. Select the code and copy it manually.', true);
    }
  }
</script>

<Dialog title={tab === 'options' ? 'Add device' : tab === 'server' ? 'Join server' : tab === 'show' ? 'Show my code' : 'Enter code'} onback={tab==='options' ? undefined : ()=>setTab('options')} {onclose}>
  {#if tab === 'options'}
    <div class="plans">
      <section>
        <div class="plan"><Icon name="pair"/><b>{plans.direct.title}</b><span>Free</span></div>
        <p>{plans.direct.detail}</p>
        <div class="direct">
          <button class="btn btn-primary" onclick={()=>setTab('show')}>Show my code</button>
          <button class="btn btn-secondary" onclick={()=>setTab('enter')}>Enter code</button>
        </div>
      </section>
      <section>
        <div class="plan"><Icon name="server"/><b>{plans.selfHosted.title}</b><span>Free</span></div>
        <p>{plans.selfHosted.detail}</p>
        <button class="link" onclick={()=>setTab('server')}>Join server</button>
        <button class="link guide" onclick={()=>api.openExternal('https://github.com/jirkacepelka/leven-connect#server').catch(e=>say(errText(e),true))}>Setup guide ↗</button>
      </section>
      <section>
        <div class="plan"><Icon name="globe"/><b>{plans.managed.title}</b><span>Coming soon</span></div>
        <p>{plans.managed.detail} Planned price · ${plans.managed.monthlyUsd}/month.</p>
      </section>
    </div>
    <div class="actions"><button class="btn btn-secondary" onclick={onclose}>Close</button></div>
  {:else if tab === 'server'}
    <p class="lead">Open your server’s page (or ask the household owner) for an invitation and paste its code. After this your devices find each other automatically.</p>
    <div class="stack">
      <label class="label" for="sc" style="margin:0">Server code</label>
      <textarea id="sc" class="field" rows="4" placeholder="zch1-…" bind:value={serverCode} spellcheck="false"></textarea>
      <label class="label" for="yn" style="margin:0">Your name <span class="sub">(only if you are new)</span></label>
      <input id="yn" class="field" bind:value={yourName} maxlength="40" autocomplete="off" />
    </div>
    <div class="actions">
      <button class="btn btn-secondary" onclick={onclose}>Cancel</button>
      <button class="btn btn-primary" disabled={!serverCode.trim() || working} onclick={join}>{working ? 'Connecting…' : 'Join'}</button>
    </div>
  {:else if tab === 'show'}
    <p class="lead">On your other device choose <b>Add device</b>, then scan or enter this code. It works once for 15 minutes.</p>
    <div class="codebox">{loading ? 'Creating a code…' : myCode}</div>
    {#if myCode}<div class="qr"><Qr text={myCode} /></div>{/if}
    <div class="actions">
      <button class="btn btn-secondary" onclick={onclose}>Close</button>
      <button class="btn btn-primary" disabled={!myCode} onclick={copy}><Icon name={copied ? 'check' : 'copy'} size={15} /> {copied ? 'Copied' : 'Copy code'}</button>
    </div>
  {:else}
    <p class="lead">Paste a code from <b>Add device → Show my code</b> on your other device.</p>
    <textarea class="field" rows="4" placeholder="zc1-…" bind:value={enteredCode} spellcheck="false" aria-label="Pairing code"></textarea>
    <div class="actions">
      <button class="btn btn-secondary" onclick={onclose}>Cancel</button>
      <button class="btn btn-primary" disabled={!enteredCode.trim() || working} onclick={pair}>{working ? 'Connecting…' : 'Pair'}</button>
    </div>
  {/if}
</Dialog>
<style>
  .plans { display:grid; gap:18px }
  .plan,.direct { display:flex; align-items:center; gap:10px; flex-wrap:wrap }
  .plan { color:var(--hue) }
  b { color:var(--text); font-weight:500; font-size:15px }
  .plan span { font-size:12px; margin-left:auto; background:var(--raised); padding:3px 8px; border-radius:6px; color:var(--muted) }
  section + section { border-top:1px solid var(--rule); padding-top:18px }
  .guide { margin-left:16px }
  p { color:var(--muted); font-size:13px; margin:8px 0 14px }
  section:last-child p { margin-bottom:0 }
</style>
