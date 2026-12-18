export interface Health { status: 'ok' }
export interface Version { version: string }

export function createClient(request: typeof fetch = fetch, timeoutMs = 5000) {
  async function read(path: string): Promise<Record<string, unknown>> {
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), timeoutMs);
    try {
      let response: Response;
      try {
        response = await request(path, { signal: controller.signal, cache: 'no-store' });
      } catch {
        throw new Error('Controleer of de server draait en probeer het opnieuw.');
      }
      if (!response.ok) throw new Error(`Het verzoek is mislukt (HTTP ${response.status}).`);
      const body: unknown = await response.json().catch(() => null);
      if (!body || typeof body !== 'object' || Array.isArray(body)) {
        throw new Error('De server gaf een ongeldig antwoord.');
      }
      return body as Record<string, unknown>;
    } catch (error) {
      if (controller.signal.aborted) throw new Error('De server antwoordde niet binnen de tijd.');
      throw error;
    } finally {
      clearTimeout(timer);
    }
  }

  return {
    async health(): Promise<Health> {
      const body = await read('/health');
      if (body.status !== 'ok') throw new Error('De server gaf een onbekende status.');
      return { status: body.status };
    },
    async version(): Promise<Version> {
      const body = await read('/api/v1/version');
      if (typeof body.version !== 'string' || !body.version.trim()) {
        throw new Error('De server gaf geen geldige versie.');
      }
      return { version: body.version };
    }
  };
}

export async function checkServer(client = createClient()) {
  const [health, version] = await Promise.allSettled([client.health(), client.version()]);
  return {
    connected: health.status === 'fulfilled',
    healthError: health.status === 'rejected' ? String(health.reason.message) : '',
    version: version.status === 'fulfilled' ? version.value.version : '',
    versionError: version.status === 'rejected' ? String(version.reason.message) : ''
  };
}
