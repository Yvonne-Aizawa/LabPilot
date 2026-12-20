<script module lang="ts">
  import type { ServiceInput } from './api/index';

  export function createServiceDraft() {
    return {
      editing: false, uncertain: null as { existingIds: Set<number>; input: ServiceInput } | null, formError: '',
      name: '', description: '', installation: 'systemd' as ServiceInput['installation_type']
    };
  }
</script>

<script lang="ts">
  import { HttpError, installationTypes, type createClient, type Device, type Service } from './api/index';

  let { client, device, draft = $bindable(), admin, inventoryLocked, refreshInventory, onSavingChange }: { client: ReturnType<typeof createClient>; device: Device; draft: ReturnType<typeof createServiceDraft>; admin: boolean; inventoryLocked: boolean; refreshInventory: () => void; onSavingChange: (saving: boolean) => void } = $props();
  let expanded = $state(false), loading = $state(false), saving = $state(false);
  let missing = $state(false);
  let rows = $state<Service[]>([]);
  let loadError = $state('');

  let newMatches = $derived.by(() => {
    const recovery = draft.uncertain;
    if (!recovery) return [];
    return rows.filter(row => !recovery.existingIds.has(row.id)
      && row.name === recovery.input.name
      && row.installation_type === recovery.input.installation_type
      && row.description === recovery.input.description);
  });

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
    if (!admin || !draft.editing || missing || draft.uncertain || saving || loading || loadError) return;
    if (!draft.name.trim()) {
      draft.formError = 'Vul een geldige naam in.';
      return;
    }
    saving = true;
    onSavingChange(true);
    draft.formError = '';
    const input = { name: draft.name.trim(), installation_type: draft.installation, description: draft.description.trim() || null };
    const existingIds = new Set(rows.map(row => row.id));
    try {
      await client.addService(device.id, input);
      draft.editing = false;
      await load();
    } catch (e) {
      if (e instanceof HttpError && e.status === 422) draft.formError = 'Controleer de naam, het installatietype en de beschrijving.';
      else if (e instanceof HttpError && e.status === 409) missing = true;
      else if (!(e instanceof HttpError) || e.status >= 500 || e.status === 408) {
        // Rust's str::trim() uses Unicode White_Space when storing the submitted name.
        const storedName = input.name.replace(/^\p{White_Space}+|\p{White_Space}+$/gu, '');
        draft.uncertain = { existingIds, input: { ...input, name: storedName } };
        await load();
      } else draft.formError = e.message;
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
    {#if admin && draft.uncertain && !missing}
      <p role="status">Opslaan is niet bevestigd.</p>
    {/if}
    {#if missing}
      <p role="alert">Het gekozen apparaat bestaat niet meer.</p>
      <button disabled={inventoryLocked} onclick={refreshInventory}>{draft.editing && admin ? 'Concept sluiten en inventaris vernieuwen' : 'Inventaris vernieuwen'}</button>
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
      {#if admin && draft.uncertain}
        <p role="status">{#if newMatches.length}
          Nieuw in de lijst met dezelfde gegevens als “{draft.uncertain.input.name}”: {newMatches.map(row => '#' + row.id).join(', ')}.
        {:else}
          Geen nieuwe service met dezelfde gegevens als “{draft.uncertain.input.name}” gevonden.
        {/if}</p>
        <button onclick={() => { draft.uncertain = null; draft.editing = false; }}>Controle afgerond</button>
        <button onclick={() => { draft.uncertain = null; }}>Service ontbreekt — concept opnieuw openen</button>
      {:else if admin && !draft.editing}
        <button onclick={() => { draft.editing = true; draft.name = ''; draft.description = ''; draft.installation = 'systemd'; draft.formError = ''; }}>Service toevoegen</button>
      {/if}
    {/if}
    {#if admin && draft.editing && (!draft.uncertain || missing)}
      <form onsubmit={save}>
        <fieldset disabled={saving || loading || missing}>
          <legend>Service toevoegen aan {device.name} (#{device.id})</legend>
          <label>Naam<input bind:value={draft.name} required /></label>
          <label>Installatietype<select bind:value={draft.installation}>
            {#each Object.entries(installationTypes) as [value, label]}<option {value}>{label}</option>{/each}
          </select></label>
          <label>Beschrijving (optioneel)<textarea bind:value={draft.description}></textarea></label>
          {#if draft.formError}<p role="alert">{draft.formError}</p>{/if}
          <button disabled={!!loadError}>Opslaan</button>
          {#if !missing}<button type="button" onclick={() => draft.editing = false}>Annuleren</button>{/if}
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
