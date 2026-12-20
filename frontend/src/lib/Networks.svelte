<script lang="ts">
  import type { createClient } from './api/index';
  import LocationSubnets from './LocationSubnets.svelte';

  let { client, admin }: { client: ReturnType<typeof createClient>; admin: boolean } = $props();
  let attempt = $state(0);
</script>

{#key attempt}
  {#await client.locations()}
    <p role="status">Locaties laden…</p>
  {:then rows}
    {#each rows as location (location.id)}
      <LocationSubnets {client} {location} {admin} />
    {:else}
      <p>Nog geen locaties geregistreerd.</p>
    {/each}
  {:catch error}
    <p role="alert">Locaties laden is mislukt. {error.message}</p>
    <button onclick={() => attempt++}>Opnieuw proberen</button>
  {/await}
{/key}
