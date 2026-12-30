<script lang="ts">
  import { onMount } from 'svelte';
  import { Pin, Maximize, Minimize } from 'lucide-svelte';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { api, errText, type ScreenPicture } from '$lib/api';

  let { peerId, name, say }: { peerId: string; name: string; say: (t: string, err?: boolean) => void } = $props();

  let problem = $state('');
  let control = $state(false);
  let fullscreen = $state(false);
  let onTop = $state(false);
  let viewOnly = $state(true);
  async function toggleFull() {
    try {
      await getCurrentWindow().setFullscreen(!fullscreen);
      fullscreen = !fullscreen;
    } catch (e) { say(errText(e), true); }
  }
  async function togglePin() {
    try {
      await getCurrentWindow().setAlwaysOnTop(!onTop);
      onTop = !onTop;
    } catch (e) { say(errText(e), true); }
  }
  function key(e: KeyboardEvent) {
    if (e.key === 'F11' || (fullscreen && e.key === 'Escape')) {
      e.preventDefault();
      toggleFull();
    }
  }
  let ratio = $state(9 / 19.5);
  let canvas: HTMLCanvasElement | undefined = $state();
  let fps = $state(0);
  let received = $state(false);
  let waiting = $state(false);

  // H.264 from the phone, decoded by the system (WebCodecs) and drawn at once.
  // They come as one stream; the phone adapts the quality to the line by itself.
  onMount(() => {
    let alive = true;
    let decoder: VideoDecoder | null = null;
    let cfg = '';
    let whole = false; // the last pictures were decoded without a gap
    let shown = 0;
    const timer = setInterval(() => {
      fps = shown;
      shown = 0;
    }, 1000);
    function decoderFor(codec: string) {
      if (decoder && decoder.state !== 'closed' && cfg === codec) return decoder;
      decoder?.close();
      cfg = codec;
      whole = false;
      decoder = new VideoDecoder({
        output: (f) => {
          if (canvas) {
            if (canvas.width !== f.displayWidth) canvas.width = f.displayWidth;
            if (canvas.height !== f.displayHeight) canvas.height = f.displayHeight;
            canvas.getContext('2d')!.drawImage(f, 0, 0);
          }
          f.close();
          shown++;
          received = true;
        },
        error: (e) => {
          problem = 'Could not play the video: ' + e.message;
          whole = false;
          decoder = null;
        }
      });
      decoder.configure({ codec, optimizeForLatency: true, avc: { format: 'annexb' } } as VideoDecoderConfig);
      return decoder;
    }
    function show(p: ScreenPicture) {
      if (!alive) return;
      problem = '';
      waiting = false;
      if (p.width && p.height) ratio = p.width / p.height;
      const d = decoderFor(p.codec);
      // Too far behind: wait for the next complete picture.
      if (d.decodeQueueSize > 6) whole = false;
      if (!p.key && !whole) return;
      whole = true;
      d.decode(new EncodedVideoChunk({ type: p.key ? 'key' : 'delta', timestamp: p.ts, data: p.data }));
    }
    (async () => {
      if (typeof VideoDecoder === 'undefined') {
        problem = 'This computer cannot play video here (WebCodecs is missing). Update the app or Windows.';
        return;
      }
      try {
        const s = (await api.screenOp(peerId, { op: 'status' })) as { control?: boolean; sharing?: boolean };
        control = !!s.control;
        if (!s.sharing) {
          // Not shared yet: the phone shows a request, and sharing starts when it is allowed there.
          waiting = true;
          await api.screenOp(peerId, { op: 'ask' });
        }
      } catch {
        /* the video request below shows the reason */
      }
      while (alive) {
        try {
          await api.screenWatch(peerId, show);
          if (alive) problem = 'The phone stopped sharing its screen.';
        } catch (e) {
          problem = waiting ? 'Waiting for you to allow it on the phone…' : errText(e);
        }
        whole = false;
        if (alive) await new Promise((r) => setTimeout(r, 1500));
      }
    })();
    return () => {
      alive = false;
      api.screenUnwatch().catch(() => {});
      clearInterval(timer);
      decoder?.close();
    };
  });

  async function send(op: Parameters<typeof api.screenOp>[1]) {
    if (!control || viewOnly) return;
    try {
      await api.screenOp(peerId, op);
    } catch (e) {
      say(errText(e), true);
    }
  }

  // Click = a tap, press and hold = long press, drag = swipe.
  let down: { x: number; y: number; t: number } | null = null;
  const at = (e: PointerEvent) => {
    const r = canvas!.getBoundingClientRect();
    return { x: Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)), y: Math.min(1, Math.max(0, (e.clientY - r.top) / r.height)) };
  };
  function pdown(e: PointerEvent) {
    if (!control || viewOnly || e.button !== 0) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    down = { ...at(e), t: performance.now() };
  }
  function pup(e: PointerEvent) {
    if (!down) return;
    const a = down;
    const b = at(e);
    down = null;
    const ms = performance.now() - a.t;
    if (Math.hypot(b.x - a.x, b.y - a.y) > 0.015) send({ op: 'swipe', x1: a.x, y1: a.y, x2: b.x, y2: b.y, ms: Math.round(Math.min(Math.max(ms, 80), 1200)) });
    else if (ms > 500) send({ op: 'hold', x: a.x, y: a.y });
    else send({ op: 'tap', x: a.x, y: a.y });
  }
  function wheel(e: WheelEvent) {
    e.preventDefault();
    const d = Math.sign(e.deltaY) * 0.3;
    send({ op: 'swipe', x1: 0.5, y1: 0.5 + d / 2, x2: 0.5, y2: 0.5 - d / 2, ms: 220 });
  }
</script>

<svelte:window onkeydown={key}/>
<div class="wrap" class:fullscreen>
  <div class="toolbar">
    <button class="tool" aria-pressed={onTop} onclick={togglePin} title="Keep on top" aria-label="Keep on top"><Pin size={16}/></button>
    {#if control}
      <button class="tool" aria-pressed={!viewOnly} onclick={()=>viewOnly=!viewOnly}>{viewOnly ? 'Enable input' : 'Disable input'}</button>
    {:else}
      <span class="sub">View only</span>
    {/if}
    <span class="sub num fps">{fps} fps</span>
    <button class="tool" onclick={toggleFull} title="Full screen (F11)" aria-label={fullscreen ? 'Exit full screen' : 'Full screen'}>
      {#if fullscreen}<Minimize size={17}/>{:else}<Maximize size={17}/>{/if}
    </button>
  </div>
  <div class="stage">
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <canvas bind:this={canvas} aria-label="Screen of {name}" class:live={control && !viewOnly} style="--ratio:{ratio}" onpointerdown={pdown} onpointerup={pup} onpointercancel={()=>down=null} onwheel={wheel}></canvas>
    {#if problem || waiting || !received}
      <div class="note">{problem || (waiting ? 'Allow screen sharing on your phone…' : 'Connecting…')}</div>
    {/if}
  </div>
  {#if control && !viewOnly && !fullscreen}
    <div class="keys">
      {#each (['back','home','recents','notifications'] as const) as action}
        <button class="tool" onclick={()=>send({op:'key',name:action})}>{action}</button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .wrap { height:100vh; display:flex; flex-direction:column; gap:8px; padding:8px; overflow:hidden }
  .stage { flex:1; min-height:0; position:relative; container-type:size; display:grid; place-items:center; background:#0b100f; border-radius:12px; overflow:hidden }
  canvas { width:min(100cqw, calc(100cqh * var(--ratio))); height:auto; aspect-ratio:var(--ratio); user-select:none; touch-action:none }
  canvas.live { cursor:pointer }
  .toolbar,.keys { display:flex; flex-wrap:wrap; gap:4px; align-items:center; justify-content:space-between }
  .tool { border-radius:8px; display:grid; place-items:center; padding:6px 9px; font-size:12px; text-transform:capitalize; min-height:34px }
  .tool:hover,.tool[aria-pressed=true] { color:var(--hue); background:var(--hue-pale) }
  .note { position:absolute; max-width:90%; padding:10px 16px; border-radius:10px; text-align:center; color:white; background:#111c }
  .fullscreen { padding:0; background:black }
  .fullscreen .stage { border-radius:0 }
  .fullscreen .toolbar { position:absolute; z-index:2; top:0; right:0; padding:6px; border-radius:0 0 0 12px; background:var(--surface); opacity:0; transition:opacity .15s }
  .fullscreen .toolbar:hover,.fullscreen .toolbar:focus-within { opacity:1 }
  .fps { font-size:11px; margin-inline:5px }
</style>