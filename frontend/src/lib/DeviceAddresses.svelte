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
        <p>{row.interface} · {row.address} · {subnet ? subnetLabel(subnet) : '#' + row.subnet_id}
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
            <button>Koppelen</button>
          </fieldset>
        </form>
      {:else if admin}<p>Registreer eerst een subnet bij deze locatie.</p>{/if}
    {/if}
  </section>
{/if}
