<script lang="ts">
  import { onMount, type Snippet } from 'svelte';
  import type { Identity } from './api';

  let { user, title, logout, loggingOut, children }: {
    user: Identity; title: string; logout: () => void; loggingOut: boolean; children: Snippet
  } = $props();

  let menu = $state<'navigation' | 'account' | null>(null);
  let navigationButton: HTMLButtonElement;
  let accountButton: HTMLButtonElement;

  let navigation: HTMLElement;
  let dashboardLink: HTMLAnchorElement;
  const mobileQuery = '(max-width: 40rem)';

  onMount(() => {
    const mobile = window.matchMedia(mobileQuery);
    function layoutChanged() {
      if (mobile.matches) {
        if (menu !== 'navigation' && navigation.contains(document.activeElement)) navigationButton.focus();
        return;
      }
      if (menu === 'navigation') menu = null;
      if (document.activeElement === navigationButton) dashboardLink.focus();
    }
    mobile.addEventListener('change', layoutChanged);
    return () => mobile.removeEventListener('change', layoutChanged);
  });

  function close() {
    if (menu === 'account') accountButton.focus();
    if (menu === 'navigation') navigationButton.focus();
    menu = null;
  }
</script>

<svelte:window onkeydown={(event) => { if (event.key === 'Escape' && menu) close(); }} />

<header>
  <div class="bar">
    <strong class="brand"><span aria-hidden="true">⌁</span> LabPilot</strong>
    <button class="mobile" bind:this={navigationButton} aria-controls="navigation"
      onblur={(event) => {
        if (!event.relatedTarget && !window.matchMedia(mobileQuery).matches) dashboardLink.focus();
      }}
      aria-expanded={menu === 'navigation'} onclick={() => menu = menu === 'navigation' ? null : 'navigation'}>Menu</button>
    <nav bind:this={navigation} onfocusout={(event) => {
      if (!event.relatedTarget && menu !== 'navigation' && window.matchMedia(mobileQuery).matches) navigationButton.focus();
    }} id="navigation" aria-label="Hoofdnavigatie" class:expanded={menu === 'navigation'}>
      <a bind:this={dashboardLink} href="/" aria-current={title === 'Dashboard' ? 'page' : undefined}
        onclick={() => { if (menu === 'navigation') close(); }}>Dashboard</a>
      <a href="/?pagina=netwerken" aria-current={title === 'Netwerken' ? 'page' : undefined}
        onclick={() => { if (menu === 'navigation') close(); }}>Netwerken</a>
    </nav>
    <div class="account">
      <button bind:this={accountButton} aria-expanded={menu === 'account'} aria-controls="account-panel"
        onclick={() => menu = menu === 'account' ? null : 'account'}>Account <span aria-hidden="true">⌄</span></button>
      <div id="account-panel" hidden={menu !== 'account'}>
        <strong>{user.username}</strong>
        <p>Rol · {user.role}</p>
        <button onclick={logout} disabled={loggingOut}>{loggingOut ? 'Bezig met uitloggen…' : 'Uitloggen'}</button>
      </div>
    </div>
  </div>
</header>
<main>
  <h1>{title}</h1>
  {@render children()}
</main>

<style>
  header { background: #153f37; color: white; }
  .bar, main { width: min(calc(100% - 2rem), 68rem); margin: auto; }
  .bar { position: relative; display: flex; align-items: center; gap: clamp(.5rem, 3vw, 3rem); min-height: 4.5rem; }
  .brand { display: flex; align-items: center; gap: .5rem; font-size: 1.35rem; letter-spacing: -.05em; }
  .brand span { background: #d7edab; color: #153f37; border-radius: .45rem; padding: 0 .25rem; font: bold 1.8rem monospace; }
  a, button { display: inline-block; font: 600 .95rem system-ui; padding: .65rem .85rem; border-radius: .45rem; }
  a { background: #d7edab; color: #193e33; text-decoration: none; }
  a:not([aria-current]) { background: transparent; color: white; }
  button { background: #26574b; color: white; border: 1px solid #669084; cursor: pointer; }
  .account { margin-left: auto; }
  #account-panel, nav.expanded { z-index: 1; }
  #account-panel { position: absolute; top: 100%; right: 0; width: min(15rem, 100%); background: white; color: #172f2c; padding: 1.2rem; box-shadow: 0 5px 20px #173a3026; border-radius: .6rem; overflow-wrap: anywhere; }
  #account-panel p { margin: .25rem 0 1rem; }
  main { padding-block: clamp(2rem, 6vw, 5rem); }
  h1 { margin: 0 0 1.6rem; font-size: clamp(2.4rem, 5vw, 3.8rem); line-height: 1; letter-spacing: -.065em; }
  :focus-visible { outline: 3px solid #70adfa; outline-offset: 3px; }
  .mobile { display: none; }
  @media (max-width: 23rem) {
    .bar { width: calc(100% - 1rem); gap: .35rem; }
    .brand { font-size: 1.15rem; }
    button { padding-inline: .5rem; }
  }
  @media (max-width: 40rem) {
    .mobile { display: block; }
    nav { display: none; }
    nav.expanded { display: block; position: absolute; inset: 100% 0 auto; padding: .8rem; border-radius: .5rem; background: #153f37; }
  }
</style>
