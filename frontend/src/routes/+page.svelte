<script lang="ts">
  import { onMount } from 'svelte';
  import { checkServer, createClient, HttpError, type Identity } from '../lib/api/index';

  import { page } from '$app/state';
  import Networks from '../lib/Networks.svelte';
  let networks = $derived(page.url.searchParams.get('pagina') === 'netwerken');
  let title = $derived(networks ? 'Netwerken' : 'Dashboard');

  import Inventory from '../lib/Inventory.svelte';
  import DashboardLayout from '../lib/DashboardLayout.svelte';

  const client = createClient();
  let view = $state<'checking' | 'login' | 'status' | 'error'>('checking');
  let user = $state<Identity>();
  let result = $state<Awaited<ReturnType<typeof checkServer>>>();
  let username = $state('');
  let password = $state('');
  let visible = $state(false);
  let loggingIn = $state(false);
  let loggingOut = $state(false);
  let message = $state('');
  let revision = 0;
  let verifying = false;

  function clearSession() {
    user = result = undefined;
    username = password = '';
    visible = false;
    view = 'login';
  }

  function detail(error: unknown) {
    return error instanceof Error ? error.message : 'Probeer het opnieuw.';
  }

  async function verify(reason: 'refresh' | 'background' | 'login' = 'refresh') {
    if (reason === 'background' && verifying) return;
    if (reason === 'refresh') result = undefined;
    verifying = true;
    const current = ++revision;
    const hadSession = !!user;
    try {
      const identity = await client.me();
      if (current !== revision) return;
      user = identity;
      view = 'status';
      if (reason !== 'background' || !result) {
        result = undefined;
        const status = await checkServer(client);
        if (current === revision) result = status;
      }
    } catch (error) {
      if (current !== revision) return;
      clearSession();
      if (error instanceof HttpError && error.status === 401) {
        if (reason === 'login') {
          message = 'De sessie kon niet worden gestart. Controleer of cookies zijn ingeschakeld en probeer opnieuw.';
        } else message = hadSession ? 'Je sessie is verlopen. Log opnieuw in.' : '';
      } else {
        view = 'error';
        message = detail(error);
      }
    } finally {
      if (current === revision) verifying = false;
    }
  }

  async function login(event: SubmitEvent) {
    event.preventDefault();
    if (loggingIn) return;
    loggingIn = true;
    message = '';
    try {
      await client.login(username, password);
      password = username = '';
      visible = false;
      view = 'checking';
      void verify('login');
    } catch (error) {
      if (error instanceof HttpError && error.status === 401) {
        message = 'De gebruikersnaam of het wachtwoord is onjuist.';
      } else if (error instanceof HttpError && error.status === 429) {
        message = 'Te veel inlogpogingen. Wacht een minuut en probeer het opnieuw.';
      } else message = detail(error);
    } finally {
      loggingIn = false;
    }
  }

  async function logout() {
    if (loggingOut) return;
    const current = ++revision;
    verifying = false;
    loggingOut = true;
    message = '';
    try {
      await client.logout();
      clearSession();
    } catch (error) {
      if (current !== revision) return;
      message = 'Uitloggen is mislukt. ' + detail(error);
      view = 'checking';
      void verify();
    } finally {
      loggingOut = false;
    }
  }

  function retry() {
    message = '';
    view = 'checking';
    void verify();
  }

  onMount(() => {
    void verify();
    function recheck() {
      if (view === 'status' && !loggingOut && !document.hidden) void verify('background');
    }
    const timer = setInterval(recheck, 30000);
    document.addEventListener('visibilitychange', recheck);
    return () => {
      ++revision;
      clearInterval(timer);
      document.removeEventListener('visibilitychange', recheck);
    };
  });
</script>

<svelte:head><title>{view === 'status' ? title + ' · LabPilot' : 'LabPilot'}</title></svelte:head>
{#if view !== 'status'}
  <main>
    <header>
      <span class="mark" aria-hidden="true">⌁</span>
      <h1>LabPilot</h1>
    </header>
    {#if view === 'checking'}
      <section><p role="status">Sessie controleren…</p></section>
    {:else if view === 'error'}
      <section>
        <h2>Sessiecontrole mislukt</h2>
        <p role="alert">{message}</p>
        <button onclick={retry}>Opnieuw proberen</button>
      </section>
    {:else if view === 'login'}
      <section aria-labelledby="login">
        <h2 id="login">Inloggen</h2>
        <p>Gebruik je lokale LabPilot-account.</p>
        <form method="post" onsubmit={login}>
          <label for="username">Gebruikersnaam</label>
          <input id="username" name="username" autocomplete="username" autocapitalize="none" spellcheck="false" bind:value={username} required />
          <label for="password">Wachtwoord</label>
          <div class="password">
            <input id="password" name="password" autocomplete="current-password" type={visible ? 'text' : 'password'} bind:value={password} required />
            <button type="button" class="secondary" aria-controls="password" aria-label={visible ? 'Wachtwoord verbergen' : 'Wachtwoord tonen'} onclick={() => visible = !visible}>{visible ? 'Verbergen' : 'Tonen'}</button>
          </div>
          {#if message}<p role="alert">{message}</p>{/if}
          <button type="submit" disabled={loggingIn}>{loggingIn ? 'Bezig met inloggen…' : 'Inloggen'}</button>
        </form>
      </section>
    {/if}
  </main>
{:else if user}
  <DashboardLayout {user} {title} {logout} {loggingOut}>
    {#if networks}
      {#key user.username + '/' + user.role}<Networks {client} admin={user.role === 'admin'} />{/key}
    {:else}
    <div class="cards">
      <section aria-labelledby="status">
        {#if message}<p role="alert">{message}</p>{/if}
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
        <button onclick={() => verify()} disabled={!result || loggingOut}>
          <span aria-hidden="true">↻</span>
          {result?.connected && result.version ? 'Status vernieuwen' : 'Opnieuw proberen'}
        </button>
      </section>
      <section aria-labelledby="inventory">
        <h2 id="inventory">Inventaris</h2>
        {#key user.username}<Inventory {client} admin={user.role === 'admin'} />{/key}
      </section>
    </div>
    {/if}
  </DashboardLayout>
{/if}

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
  form { display: grid; gap: .55rem; margin-top: 1.5rem; }
  label { font-weight: 600; }
  label:not(:first-child) { margin-top: .65rem; }
  input { width: 100%; min-width: 0; border: 1px solid #83988d; border-radius: .5rem; padding: .8rem; font: inherit; color: inherit; }
  .password { display: flex; gap: .5rem; align-items: center; }
  .secondary { background: #e8efe9; color: #184a40; }
  .secondary:hover:enabled { background: #d9e7dc; }
  form button[type="submit"] { margin-top: 1rem; }
  :focus-visible { outline: 3px solid #28644e; outline-offset: 3px; }
  [role="alert"] { color: #8a3320; }
  .cards { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 1rem; }
  .cards section { margin: 0; padding: clamp(1.25rem, 3vw, 2rem); overflow-wrap: anywhere; }
  .cards h2 { font-size: 1.6rem; }
  @media (max-width: 48rem) { .cards { grid-template-columns: minmax(0, 1fr); } }
</style>
