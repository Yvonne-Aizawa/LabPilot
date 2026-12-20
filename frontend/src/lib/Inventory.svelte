<script lang="ts">
  import DeviceAddresses from './DeviceAddresses.svelte';
  import DeviceServices, { createServiceDraft } from './DeviceServices.svelte';
  import { onMount, tick } from 'svelte';
  import { HttpError, type Collection, type createClient, type Location, type Device } from './api/index';

  let { client, admin }: { client: ReturnType<typeof createClient>; admin: boolean } = $props();
  let locations = $state<Location[]>([]);
  let devices = $state<Device[]>([]);
  let serviceDrafts = $state<Record<number, ReturnType<typeof createServiceDraft>>>({});
  let loading = $state(true);
  let loaded = $state(false);
  let busy = $state(false);
  let pendingServiceSaves = $state(0);
  const inventoryLocked = $derived(busy || pendingServiceSaves > 0);

  function serviceSavingChanged(saving: boolean) {
    pendingServiceSaves += saving ? 1 : -1;
  }

  let error = $state('');
  let refreshNeeded = $state(false);
  let missingItem = $state(false);
  let form = $state<Collection>();
  let id = $state<number>();
  let name = $state(''), labels = $state(''), notes = $state('');
  let hostname = $state(''), ip = $state(''), location_id = $state<number>();
  let baseline = $state<Location | Device>();
  let reviewing = $state(false);
  let uncertain = $state(false);
  let stale = $state(false);
  let nameField = $state<HTMLInputElement>();

  const currentLocationId = $derived(baseline && 'location_id' in baseline ? baseline.location_id : undefined);
  function locationLabel(loc: Location) {
    return `#${loc.id} — ${loc.name}`;
  }

  function ambiguous(e: unknown) {
    return !(e instanceof HttpError) || e.status >= 500 || e.status === 408;
  }

  function report(e: unknown) {
    return e instanceof Error ? e.message : 'Probeer het opnieuw.';
  }

  async function load() {
    loading = true;
    loaded = false;
    error = '';
    try {
      const [nextLocations, nextDevices] = await Promise.all([client.locations(), client.devices()]);
      const locationIds = new Set(nextLocations.map(loc => loc.id));
      if (nextDevices.some(device => !locationIds.has(device.location_id))) {
        throw new Error('De inventaris is tijdens het laden gewijzigd. Laad de inventaris opnieuw.');
      }
      if (stale && baseline) {
        const latestDevice = form === 'devices' ? nextDevices.find(row => row.id === id) : undefined;
        const latest = form === 'devices' ? latestDevice : nextLocations.find(row => row.id === id);
        if (!latest) {
          missingItem = true;
          error = missingMessage(form!) + ' Annuleer om de inventaris opnieuw te laden.';
        } else {
          if (name === baseline.name) name = latest.name;
          if (labels === baseline.labels) labels = latest.labels;
          if (notes === baseline.notes) notes = latest.notes;
          if ('hostname' in baseline && latestDevice) {
            if (hostname === baseline.hostname) hostname = latestDevice.hostname;
            if (ip === baseline.ip) ip = latestDevice.ip;
            if (location_id === baseline.location_id) location_id = latestDevice.location_id;
          }
          reviewing = true;
          baseline = latest;
          error = 'Controleer de bijgewerkte velden en je eigen wijzigingen voordat je opslaat.';
        }
        stale = false;
      }
      locations = nextLocations;
      serviceDrafts = Object.fromEntries(nextDevices.map(device => [
        device.id, serviceDrafts[device.id] ?? createServiceDraft()
      ]));
      devices = nextDevices;
      if (form === 'devices' && !locations.some(loc => loc.id === location_id)) {
        location_id = undefined;
        error = locations.length ? 'Kies een andere locatie.' : 'Er zijn geen locaties beschikbaar.';
      }
      refreshNeeded = form === 'devices' && !locations.length;
      loaded = true;
    } catch (e) { error = report(e); }
    finally { loading = false; }
  }
  onMount(() => { void load(); });

  async function edit(kind: Collection, row?: Location | Device) {
    if (inventoryLocked) return;
    reviewing = false;
    uncertain = false;
    form = kind;
    id = row?.id;
    baseline = row;
    name = row?.name ?? '';
    labels = row?.labels ?? '';
    notes = row?.notes ?? '';
    const device = row && 'location_id' in row ? row : undefined;
    hostname = device?.hostname ?? '';
    ip = device?.ip ?? '';
    location_id = device?.location_id ?? locations[0]?.id;
    error = '';
    await tick();
    nameField?.focus();
  }

  function missingMessage(kind: Collection) {
    return kind === 'locations' ? 'Deze locatie bestaat niet meer.' : 'Dit apparaat bestaat niet meer.';
  }

  async function cancel() {
    const reloadNeeded = missingItem || refreshNeeded || stale;
    stale = false;
    form = undefined;
    uncertain = false;
    refreshNeeded = false;
    error = '';
    missingItem = false;
    if (reloadNeeded) await load();
  }

  $effect(() => {
    if (!admin && form && (uncertain || stale || missingItem || refreshNeeded) && !busy && !loading) void cancel();
  });

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!admin || !form || busy || !loaded || uncertain || missingItem || stale) return;
    if (!name.trim() || name.includes('\0')) {
      error = 'Vul een geldige naam in.';
      nameField?.focus();
      return;
    }
    if (form === 'devices' && !hostname.trim() && !ip.trim()) {
      error = 'Vul een hostnaam of IP-adres in.';
      return;
    }
    const fields = { revision: baseline?.revision, name: name.trim(), labels, notes };
    busy = true;
    try {
      await client.mutate(form, id, form === 'locations' ? fields : { ...fields, hostname: hostname.trim(), ip: ip.trim(), location_id: location_id! });
      form = undefined;
      await load();
    } catch (e) {
      if (form && id !== undefined && e instanceof HttpError && e.status === 404) {
        missingItem = true;
        error = missingMessage(form) + ' Annuleer om de inventaris opnieuw te laden.';
      } else if (baseline && e instanceof HttpError && e.status === 412) {
        stale = true;
        error = 'Een andere beheerder heeft dit record gewijzigd. Vernieuw de gegevens om je concept te vergelijken.';
      } else if (form === 'devices' && e instanceof HttpError && e.status === 409) {
        location_id = undefined;
        error = id === undefined ? 'De gekozen locatie bestaat niet meer. Vernieuw de locaties en kies een andere locatie.'
          : 'De gekozen locatie bestaat niet meer of het apparaat heeft nog gekoppelde IP-adressen. Controleer de locatie en koppel adressen los voordat je het apparaat verplaatst.';
        refreshNeeded = true;
      } else if (e instanceof HttpError && e.status === 422) {
        error = form === 'devices' ? 'Controleer de hostnaam en het IP-adres.' : 'Controleer de naam, labels en notities.';
      } else if (ambiguous(e) && id === undefined) {
        uncertain = true;
        await load();
      } else {
        if (ambiguous(e)) stale = true;
        error = report(e);
      }
    } finally { busy = false; }
  }

  async function remove(kind: Collection, row: Location) {
    if (inventoryLocked || !confirm('“' + row.name + '” verwijderen?')) return;
    busy = true;
    try {
      await client.remove(kind, row.id, row.revision);
      await load();
    } catch (e) {
      if (e instanceof HttpError && e.status === 404) {
        loaded = false;
        error = missingMessage(kind);
      } else if (e instanceof HttpError && e.status === 412) {
        await load();
        if (loaded) error = 'Het record is gewijzigd. Controleer de actuele gegevens en bevestig het verwijderen opnieuw.';
      } else if (kind === 'locations' && e instanceof HttpError && e.status === 409) {
        error = 'Verplaats of verwijder eerst de apparaten op deze locatie.';
        refreshNeeded = true;
      } else {
        if (ambiguous(e)) loaded = false;
        error = report(e);
      }
    } finally { busy = false; }
  }
</script>

{#if error}<p role="alert">{error}</p>{/if}
{#if loading || (!admin && form && busy)}<p role="status">Inventaris laden…</p>
{:else if !loaded}<button onclick={load}>Inventaris opnieuw laden</button>
{:else if admin && form && !uncertain}
  <form onsubmit={save}>
    <h3>{form === 'locations' ? 'Locatie' : 'Apparaat'} {id ? 'wijzigen' : 'toevoegen'}</h3>
    <fieldset disabled={busy}>
      {#if reviewing && baseline}
        <details><summary>Opgeslagen gegevens vergelijken</summary>
          <p>Naam: {baseline.name}<br />Labels: {baseline.labels}<br />Notities: {baseline.notes}</p>
          {#if 'location_id' in baseline}
            <p>Locatie: {locations.find(loc => loc.id === currentLocationId)?.name} (#{currentLocationId})<br />Hostnaam: {baseline.hostname}<br />IP-adres: {baseline.ip}</p>
          {/if}
        </details>
      {/if}
      <label>Naam<input bind:this={nameField} bind:value={name} maxlength="120" required /></label>
      {#if form === 'devices'}
        <label>Locatie<select bind:value={location_id} required><option value={undefined} disabled>Kies een locatie</option>{#each locations as loc (loc.id)}<option value={loc.id}>{locationLabel(loc)}</option>{/each}</select></label>
        {#if refreshNeeded}<button type="button" onclick={load}>Locaties vernieuwen</button>{/if}
        <p>Vul een hostnaam, een IP-adres of beide in.</p>
        <label>Hostnaam<input bind:value={hostname} maxlength="254" /></label>
        <label>IP-adres<input bind:value={ip} maxlength="45" /></label>
      {/if}
      <label>Labels (kommagescheiden)<input bind:value={labels} maxlength="500" /></label>
      <label>Notities<textarea bind:value={notes} maxlength="2000"></textarea></label>
      {#if stale}<button type="button" onclick={load}>Gegevens vernieuwen</button>{/if}
      <div class="actions"><button class="primary" disabled={stale || missingItem || (form === 'devices' && (refreshNeeded || !location_id))}>Opslaan</button><button type="button" onclick={cancel}>Annuleren</button></div>
    </fieldset>
  </form>
{:else}
  {#if refreshNeeded}<button disabled={inventoryLocked} onclick={load}>Inventaris vernieuwen</button>{/if}
  {#if admin && uncertain && form}
    <p role="status">De uitkomst van de aanmaak is onbekend. Controleer hieronder of “{name}” al in de inventaris staat.</p>
    <div class="actions">
      <button onclick={cancel}>Controle afgerond</button>
      <button onclick={() => { uncertain = false; }}>Record ontbreekt — nieuwe aanmaak starten</button>
    </div>
  {:else if admin}
    <div class="actions"><button class="primary" disabled={inventoryLocked} onclick={() => edit('locations')}>Locatie toevoegen</button>
      {#if locations.length}<button disabled={inventoryLocked} onclick={() => edit('devices')}>Apparaat toevoegen</button>{/if}
    </div>
  {/if}
  {#if !locations.length}<p>Nog geen inventaris beschikbaar</p>{/if}
  {#each locations as loc (loc.id)}
    {@const members = devices.filter(d => d.location_id === loc.id)}
    <article>
      <h3>{locationLabel(loc)}</h3>
      {#if loc.labels}<small>{loc.labels}</small>{/if}
      {#if loc.notes}<p>{loc.notes}</p>{/if}
      {#if admin && !uncertain}<div class="actions"><button disabled={inventoryLocked} onclick={() => edit('locations', loc)}>Locatie wijzigen</button>
        {#if !members.length}<button disabled={inventoryLocked} onclick={() => remove('locations', loc)}>Locatie verwijderen</button>{/if}</div>{/if}
      {#each members as device (device.id)}
        <div class="device">
          <h4>{device.name}</h4>
          <code>{[device.hostname, device.ip].filter(Boolean).join(' · ')}</code>
          <DeviceAddresses {client} {device} admin={admin && !uncertain && !inventoryLocked} />
          <DeviceServices bind:draft={serviceDrafts[device.id]} {inventoryLocked} refreshInventory={() => { if (!inventoryLocked) void load(); }} onSavingChange={serviceSavingChanged} {client} {device} admin={admin && !uncertain && !busy} />
          {#if device.labels}<small>{device.labels}</small>{/if}
          {#if device.notes}<p>{device.notes}</p>{/if}
          {#if admin && !uncertain}<div class="actions"><button disabled={inventoryLocked} onclick={() => edit('devices', device)}>Apparaat wijzigen</button>
            <button disabled={inventoryLocked} onclick={() => remove('devices', device)}>Apparaat verwijderen</button></div>{/if}
        </div>
      {:else}<p>Nog geen apparaten op deze locatie.</p>{/each}
    </article>
  {/each}
{/if}

<style>
  article { margin-top: 1.25rem; border-top: 1px solid #cdd8cf; padding-top: 1rem; }
  h3,h4 { margin: .6rem 0; }
  small { display: block; color: #425f52; }
  p { white-space: pre-line; }
  .device { border-left: 3px solid #92b8a0; background: #f4f7f2; padding: .8rem 1rem; margin-top: .9rem; }
  .actions { display: flex; flex-wrap: wrap; gap: .5rem; margin-top: .9rem; }
  button { font: inherit; color: #184a40; background: #e8efe9; border: 0; border-radius: .45rem; padding: .65rem .8rem; cursor: pointer; }
  .primary { color: white; background: #184a40; }
  fieldset { display: grid; min-width: 0; border: 0; padding: 0; gap: .7rem; }
  label { display: grid; gap: .25rem; font-weight: 600; }
  input,select,textarea { width: 100%; min-width: 0; padding: .65rem; font: inherit; border: 1px solid #83988d; border-radius: .4rem; }
  [role="alert"] { color: #8a3320; }
</style>
