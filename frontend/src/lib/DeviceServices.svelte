<script lang="ts">
  import { HttpError, installationTypes, type createClient, type Device, type Service, type ServiceInput } from './api/index';

  let { client, device, admin, inventoryLocked, refreshInventory, onSavingChange }: { client: ReturnType<typeof createClient>; device: Device; admin: boolean; inventoryLocked: boolean; refreshInventory: () => void; onSavingChange: (saving: boolean) => void } = $props();
  let expanded = $state(false), loading = $state(false), saving = $state(false), editing = $state(false);
  let missing = $state(false);
  let uncertain = $state(false);
  let rows = $state<Service[]>([]);
  let loadError = $state(''), formError = $state('');
  let name = $state(''), description = $state('');
  let installation = $state<ServiceInput['installation_type']>('systemd');

  async function load() {
    loading = true;
    loadError = '';
    try { rows = await client.services(device.id); }
    catch (e) {
      if (e instanceof HttpError && e.status === 404) missing = true;
      else loadError = e instanceof Error ? e.message : 'Services laden is mislukt.';
    }
    finally { loading = false; }
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!admin || !editing || missing || uncertain || saving || loading || loadError) return;
    if (!name.trim()) {
      formError = 'Vul een geldige naam in.';
      return;
    }
    saving = true;
    onSavingChange(true);
    formError = '';
    try {
      await client.addService(device.id, { name: name.trim(), installation_type: installation, description: description.trim() || null });
      editing = false;
      await load();
    } catch (e) {
      if (e instanceof HttpError && e.status === 422) formError = 'Controleer de naam, het installatietype en de beschrijving.';
      else if (e instanceof HttpError && e.status === 409) missing = true;
      else if (!(e instanceof HttpError) || e.status >= 500 || e.status === 408) {
        uncertain = true;
        await load();
      } else formError = e.message;
    } finally {
      saving = false;
      onSavingChange(false);
    }
  }
</script>

<section aria-label={'Services van ' + device.name}>
  <button aria-expanded={expanded} disabled={loading || saving} onclick={() => {
    expanded = !expanded;
    if (expanded && !missing) void load();
  }}>Services {expanded ? 'verbergen' : 'tonen'}</button>
  {#if expanded}
    {#if admin && uncertain && !missing}
      <p role="status">Opslaan is niet bevestigd. Controleer of “{name}” in de servicelijst staat.</p>
    {/if}
    {#if missing}
      <p role="alert">Het gekozen apparaat bestaat niet meer.</p>
      <button disabled={inventoryLocked} onclick={refreshInventory}>{editing && admin ? 'Concept sluiten en inventaris vernieuwen' : 'Inventaris vernieuwen'}</button>
    {:else if loading}<p role="status">Services laden…</p>
    {:else if loadError}<p role="alert">{loadError}</p><button onclick={load}>Services opnieuw laden</button>
    {:else}
      {#if rows.length}
        <ul>{#each rows as row (row.id)}
          <li><strong>{row.name}</strong> · {installationTypes[row.installation_type]}
            {#if row.description}<p>{row.description}</p>{/if}
          </li>
        {/each}</ul>
      {:else}<p>Nog geen services op dit apparaat.</p>{/if}
      {#if admin && uncertain}
        <button onclick={() => { uncertain = false; editing = false; }}>Controle afgerond</button>
        <button onclick={() => { uncertain = false; }}>Service ontbreekt — concept opnieuw openen</button>
      {:else if admin && !editing}
        <button onclick={() => { editing = true; name = ''; description = ''; installation = 'systemd'; formError = ''; }}>Service toevoegen</button>
      {/if}
    {/if}
    {#if admin && editing && (!uncertain || missing)}
      <form onsubmit={save}>
        <fieldset disabled={saving || loading || missing}>
          <legend>Service toevoegen aan {device.name} (#{device.id})</legend>
          <label>Naam<input bind:value={name} required /></label>
          <label>Installatietype<select bind:value={installation}>
            {#each Object.entries(installationTypes) as [value, label]}<option {value}>{label}</option>{/each}
          </select></label>
          <label>Beschrijving (optioneel)<textarea bind:value={description}></textarea></label>
          {#if formError}<p role="alert">{formError}</p>{/if}
          <button disabled={!!loadError}>Opslaan</button>
          {#if !missing}<button type="button" onclick={() => editing = false}>Annuleren</button>{/if}
        </fieldset>
      </form>
    {/if}
  {/if}
</section>

<style>
  section { margin: .7rem 0; overflow-wrap: anywhere; }
  fieldset { min-width: 0; padding: .6rem; }
  label { display: grid; gap: .25rem; margin-bottom: .6rem; }
  input, select, textarea { min-width: 0; width: 100%; padding: .5rem; font: inherit; }
  button { font: inherit; color: #184a40; background: #e8efe9; border: 0; border-radius: .45rem; padding: .65rem .8rem; cursor: pointer; }
  [role="alert"] { color: #8a3320; }
  li p { white-space: pre-line; }
</style>
