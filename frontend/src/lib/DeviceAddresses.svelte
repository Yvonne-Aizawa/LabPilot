<script lang="ts">
  import { HttpError, type Address, type createClient, type Device, type Subnet } from './api/index';

  let { client, device, admin, inventoryLocked, onSavingChange }: { client: ReturnType<typeof createClient>; device: Device; admin: boolean; inventoryLocked: boolean; onSavingChange: (saving: boolean) => void } = $props();
  let open = $state(false), busy = $state(false), loaded = $state(false);
  let rows = $state<Address[]>([]), subnets = $state<Subnet[]>([]);
  let name = $state(''), address = $state(''), subnetId = $state<number>();
  let error = $state('');

  function subnetLabel(subnet: Subnet) {
    return `#${subnet.id} — ${subnet.name} (${subnet.cidr})${subnet.vlan_id === null ? '' : ' · VLAN ' + subnet.vlan_id}`;
  }

  async function load() {
    loaded = false;
    [rows, subnets] = await Promise.all([client.addresses(device.id), client.subnets(device.location_id)]);
    loaded = true;
  }

  async function refresh(mutate?: () => Promise<void>) {
    if (busy || (mutate && (!admin || inventoryLocked))) return;
    busy = true;
    if (mutate) onSavingChange(true);
    error = '';
    try {
      if (mutate) await mutate();
      await load();
    } catch (e) {
      error = e instanceof HttpError && e.status === 409 ? 'Dit IP-adres is al gekoppeld binnen dit subnet.'
        : e instanceof HttpError && e.status === 422 ? 'Controleer de interface, de locatie en of het IP-adres binnen het subnet valt.'
        : 'Herlaad de adressen om de huidige registraties te controleren.';
    } finally {
      busy = false;
      if (mutate) onSavingChange(false);
    }
  }
  async function assign() {
    if (!subnetId) return;
    await client.assignAddress(device.id, { interface: name.trim(), address: address.trim(), subnet_id: subnetId });
    address = '';
  }
</script>

<button disabled={busy} aria-expanded={open} onclick={() => { open = !open; if (open) void refresh(); }}>Netwerkinterfaces</button>
{#if open}
  <section aria-label={'Netwerkinterfaces van ' + device.name}>
    {#if busy}<p role="status">Adressen laden…</p>{/if}
    {#if error}<p role="alert">{error}</p><button disabled={busy} onclick={() => refresh()}>Adressen herladen</button>{/if}
    {#if loaded}
      {#each rows as row (row.id)}
        {@const subnet = subnets.find(item => item.id === row.subnet_id)}
        <p class="address"><span>{row.interface} · {row.address} · {subnet ? subnetLabel(subnet) : '#' + row.subnet_id}</span>
          {#if admin}<button disabled={busy || inventoryLocked} onclick={() => refresh(() => client.detachAddress(device.id, row.id))}>Loskoppelen</button>{/if}
        </p>
      {:else}<p>Geen gekoppelde adressen.</p>{/each}
      {#if admin && subnets.length}
        <form onsubmit={(e) => { e.preventDefault(); void refresh(assign); }}>
          <fieldset disabled={busy || inventoryLocked}>
            <legend>IP-adres koppelen</legend>
            <label>Interfacenaam <input required maxlength="120" bind:value={name} /></label>
            <label>Subnet <select required bind:value={subnetId}><option value={undefined}>Kies een subnet</option>
              {#each subnets as subnet (subnet.id)}<option value={subnet.id}>{subnetLabel(subnet)}</option>{/each}
            </select></label>
            <label>IP-adres <input required bind:value={address} /></label>
            <button type="submit">Koppelen</button>
          </fieldset>
        </form>
      {:else if admin}<p>Registreer eerst een subnet bij deze locatie.</p>{/if}
    {/if}
  </section>
{/if}

<style>
  section { margin: .7rem 0; overflow-wrap: anywhere; }
  .address { display: flex; flex-wrap: wrap; align-items: center; gap: .5rem; }
  fieldset {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 12rem), 1fr));
    align-items: end;
    gap: .7rem;
    min-width: 0;
    margin: 0;
    border: 0;
    padding: 0;
  }
  legend { margin-bottom: .7rem; }
  label { display: grid; min-width: 0; gap: .25rem; font-weight: 600; }
  input, select { width: 100%; min-width: 0; padding: .65rem; font: inherit; border: 1px solid #83988d; border-radius: .4rem; }
  button { font: inherit; color: #184a40; background: #e8efe9; border: 0; border-radius: .45rem; padding: .65rem .8rem; cursor: pointer; }
  button[aria-expanded] { display: block; margin-top: .7rem; }
  button[type="submit"] { justify-self: start; color: white; background: #184a40; }
  :focus-visible { outline: 3px solid #28644e; outline-offset: 3px; }
  :disabled:is(button, input, select) { opacity: .65; cursor: wait; }
  [role="alert"] { color: #8a3320; }
</style>
