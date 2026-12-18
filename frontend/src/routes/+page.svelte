<script lang="ts">
  import { onMount } from 'svelte';
  import { checkServer } from '../lib/api/index';

  let result = $state<Awaited<ReturnType<typeof checkServer>>>();
  async function refresh() {
    result = undefined;
    result = await checkServer();
  }
  onMount(() => { void refresh(); });
</script>

<svelte:head><title>LabPilot</title></svelte:head>
<main>
  <header>
    <span class="mark" aria-hidden="true">⌁</span>
    <h1>LabPilot</h1>
  </header>
  <section aria-labelledby="status">
    <h2 id="status">Serverstatus</h2>
    <div aria-live="polite">
      <dl>
        <div>
          <dt>Verbinding</dt>
          <dd class:online={result?.connected}>
            <span class="dot" aria-hidden="true"></span>
            {result ? (result.connected ? 'Bereikbaar' : 'Controle mislukt') : 'Controleren…'}
          </dd>
        </div>
        <div><dt>Serverversie</dt><dd class="version">{result ? result.version || 'Onbekend' : 'Ophalen…'}</dd></div>
      </dl>
      {#if result?.healthError}<p>Verbindingscontrole mislukt. {result.healthError}</p>{/if}
      {#if result?.versionError && (!result.healthError || result.versionError !== result.healthError)}
        <p>Serverversie ophalen mislukt. {result.versionError}</p>
      {/if}
    </div>
    <button onclick={refresh} disabled={!result}>
      <span aria-hidden="true">↻</span>
      {result?.connected && result.version ? 'Status vernieuwen' : 'Opnieuw proberen'}
    </button>
  </section>
</main>

<style>
  :global(*) { box-sizing: border-box; }
  :global(body) { margin: 0; background: #f2f5f1; color: #172f2c; font-family: system-ui, sans-serif; }
  main { width: min(100% - 2.5rem, 42rem); margin: clamp(2rem, 10vh, 7rem) auto; }
  header { display: flex; align-items: center; gap: .75rem; padding-bottom: 1.3rem; border-bottom: 2px solid #224840; }
  .mark { display: grid; place-items: center; width: 2.6rem; height: 2.6rem; border-radius: .65rem; background: #184a40; color: #deffa7; font: bold 2.5rem/1 monospace; }
  h1 { margin: 0; font-size: 1.7rem; letter-spacing: -.05em; }
  section { margin-top: 2rem; background: white; border: 1px solid #ced8d1; border-radius: 1rem; padding: clamp(1.3rem, 5vw, 2.6rem); }
  h2 { margin: 0; font-size: clamp(2rem, 6vw, 3rem); font-weight: 550; letter-spacing: -.06em; }
  dl { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 12rem), 1fr)); gap: 1.4rem; margin: 1.7rem 0; padding: 1.4rem 0; border-block: 1px solid #dce3da; }
  dt { color: #56685e; margin-bottom: .5rem; }
  dd { margin: 0; font-size: 1.25rem; font-weight: 600; overflow-wrap: anywhere; }
  .version { font-family: ui-monospace, monospace; }
  .dot { display: inline-block; width: .65rem; height: .65rem; border-radius: 50%; background: #84796b; }
  .online .dot { background: #248054; }
  p { line-height: 1.5; }
  button { border: 0; border-radius: .5rem; padding: .8rem 1.1rem; background: #184a40; color: white; font: 600 .95rem system-ui; cursor: pointer; }
  button span { margin-right: .4rem; }
  button:hover:enabled { background: #226454; }
  button:disabled { opacity: .65; cursor: wait; }
</style>
