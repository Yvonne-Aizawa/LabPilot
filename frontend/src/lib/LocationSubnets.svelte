<script lang="ts">
  import { onMount } from 'svelte';
  import { HttpError, type createClient, type Location, type Subnet } from './api/index';

  let { client, location, admin }: { client: ReturnType<typeof createClient>; location: Location; admin: boolean } = $props();
  let rows = $state<Subnet[]>([]);
  let loading = $state(true), busy = $state(false);
  let loadError = $state(''), message = $state('');
  let needsReload = $state(false);
  let editing = $state(false), original = $state<Subnet | null>(null);
  let name = $state(''), cidr = $state(''), gateway = $state('');
  let vlan = $state<number>();

  async function load() {
    loading = true;
    loadError = '';
    try { rows = await client.subnets(location.id); }
    catch (e) { loadError = e instanceof Error ? e.message : 'Probeer het opnieuw.'; }
    finally { loading = false; }
  }
  onMount(() => { void load(); });

  function edit(row: Subnet | null) {
    original = row;
    name = row?.name ?? '';
    cidr = row?.cidr ?? '';
    vlan = row?.vlan_id ?? undefined;
    gateway = row?.gateway ?? '';
    message = '';
    editing = true;
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!admin || busy || needsReload) return;
    busy = true;
    message = '';
    try {
      await client.saveSubnet(location.id, { name: name.trim(), cidr: cidr.trim(), vlan_id: vlan ?? null, gateway: gateway.trim() || null }, original);
      editing = false;
      await load();
    } catch (e) {
      if (e instanceof HttpError && e.status === 422) message = 'Controleer de naam, het netwerkadres met prefixlengte, de VLAN-ID en of de gateway binnen het subnet valt.';
      else if (original && e instanceof HttpError && e.status === 409) message = 'Een gekoppeld IP-adres valt buiten het nieuwe subnet. Koppel dat adres eerst los.';
      else {
        needsReload = true;
        message = e instanceof HttpError && e.status === 412
          ? 'Deze registratie is gewijzigd. Herlaad de pagina voor de huidige gegevens.'
          : 'Opslaan is niet bevestigd. Herlaad de pagina en controleer de registratie.';
      }
    } finally { busy = false; }
  }

  async function remove(row: Subnet) {
    if (!admin || busy || needsReload || !window.confirm(`Subnet “${row.name}” (${row.cidr}) verwijderen?`)) return;
    busy = true;
    message = '';
    try {
      await client.removeSubnet(row);
      rows = rows.filter(item => item.id !== row.id);
    } catch (e) {
      if (e instanceof HttpError && e.status === 409) {
        message = 'Dit subnet heeft nog koppelingen. Verwijder eerst de koppelingen.';
      } else {
        needsReload = true;
        message = 'Verwijderen is niet bevestigd. Herlaad de pagina en controleer de registratie.';
      }
    } finally { busy = false; }
  }
</script>

<section aria-label={'Subnetten van ' + location.name}>
  <h2>{location.name}</h2>
  {#if loading}<p role="status">Subnetten laden…</p>
  {:else if loadError}
    <p role="alert">Subnetten laden is mislukt. {loadError}</p>
    <button onclick={load}>Opnieuw proberen</button>
  {:else}
    {#each rows as row (row.id)}
      <article>
        <h3>{row.name}</h3>
        <dl>
          <div><dt>CIDR</dt><dd>{row.cidr}</dd></div>
          <div><dt>VLAN-ID</dt><dd>{row.vlan_id ?? '—'}</dd></div>
          <div><dt>Gateway</dt><dd>{row.gateway ?? '—'}</dd></div>
        </dl>
        {#if admin && !editing}
          <button disabled={busy || needsReload} onclick={() => edit(row)}>Wijzigen</button>
          <button disabled={busy || needsReload} onclick={() => remove(row)}>Verwijderen</button>
        {/if}
      </article>
    {:else}
      <p>Nog geen subnetten op deze locatie.</p>
    {/each}
    {#if admin && editing}
      <form onsubmit={save}>
        <fieldset disabled={busy}>
          <legend>{original ? 'Subnet wijzigen' : 'Subnet toevoegen'}</legend>
          <label>Naam<input required maxlength="120" bind:value={name} /></label>
          <label>CIDR<input required bind:value={cidr} placeholder="192.168.10.0/24" /></label>
          <label>VLAN-ID (optioneel)<input type="number" min="1" max="4094" bind:value={vlan} /></label>
          <label>Gateway (optioneel)<input bind:value={gateway} /></label>
          <button disabled={needsReload}>Opslaan</button>
          <button type="button" onclick={() => { editing = false; if (!needsReload) message = ''; }}>Annuleren</button>
        </fieldset>
      </form>
    {:else if admin}
      <button disabled={busy || needsReload} onclick={() => edit(null)}>Subnet toevoegen</button>
    {/if}
    {#if message}<p role="alert">{message}</p>{/if}
  {/if}
</section>

<style>
  section { background: white; border: 1px solid #ced8d1; border-radius: 1rem; margin-bottom: 1rem; padding: clamp(1rem, 3vw, 2rem); overflow-wrap: anywhere; }
  h2, h3 { margin: 0; }
  article { padding: 1rem 0; margin-bottom: .75rem; border-bottom: 1px solid #ced8d1; }
  dl { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 12rem), 1fr)); gap: .75rem; }
  dt { color: #56685e; }
  dd { margin: .25rem 0; }
  fieldset { min-width: 0; max-width: 32rem; }
  label { display: grid; gap: .25rem; margin-bottom: .75rem; }
  input { min-width: 0; padding: .5rem; font: inherit; }
  button { background: #e8efe9; color: #184a40; border: 0; border-radius: .45rem; padding: .65rem .8rem; font: inherit; cursor: pointer; }
  [role="alert"] { color: #8a3320; }
</style>
