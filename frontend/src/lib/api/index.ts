export interface Health { status: 'ok' }
export interface Version { version: string }

export interface Identity { username: string; role: string }

export interface Location { revision: number; id: number; name: string; labels: string; notes: string }
export interface SubnetInput { name: string; cidr: string; vlan_id: number | null; gateway: string | null }
export interface Subnet extends SubnetInput { id: number; revision: number; location_id: number }

function validSubnet(value: unknown, locationId: number): value is Subnet {
  if (!value || typeof value !== 'object') return false;
  const row = value as Record<string, unknown>;
  return Number.isSafeInteger(row.id) && row.location_id === locationId
    && typeof row.revision === 'number' && Number.isSafeInteger(row.revision) && row.revision > 0
    && typeof row.name === 'string' && typeof row.cidr === 'string'
    && (row.vlan_id === null || Number.isSafeInteger(row.vlan_id))
    && (row.gateway === null || typeof row.gateway === 'string');
}

export interface AddressInput { interface: string; subnet_id: number; address: string }
export interface Address extends AddressInput { id: number }

export interface Device extends Location { location_id: number; hostname: string; ip: string }
export const installationTypes = {
  systemd: 'systemd',
  docker_compose: 'Docker Compose',
  lxc: 'LXC',
  vm: 'Virtuele machine (VM)',
  docker_container: 'Docker Container',
  other: 'Overig'
} as const;
export interface ServiceInput { name: string; installation_type: keyof typeof installationTypes; description: string | null }
export interface Service extends ServiceInput { revision: number; id: number; device_id: number }

function validService(value: unknown, deviceId: number): value is Service {
  if (!value || typeof value !== 'object') return false;
  const row = value as Record<string, unknown>;
  return typeof row.revision === 'number' && Number.isSafeInteger(row.revision) && row.revision > 0
    && Number.isSafeInteger(row.id) && row.device_id === deviceId && typeof row.name === 'string'
    && typeof row.installation_type === 'string' && Object.hasOwn(installationTypes, row.installation_type)
    && (row.description === null || typeof row.description === 'string');
}

export type Collection = 'locations' | 'devices';

export class HttpError extends Error {
  status: number;
  constructor(status: number) {
    super(`Het verzoek is mislukt (HTTP ${status}).`);
    this.status = status;
  }
}

export function createClient(request: typeof fetch = fetch, timeoutMs = 5000) {
  async function send(path: string, options: RequestInit = {}, empty = false): Promise<unknown> {
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), timeoutMs);
    try {
      let response: Response;
      try {
        response = await request(path, { ...options, signal: controller.signal, cache: 'no-store', credentials: 'same-origin' });
      } catch {
        throw new Error('Controleer of de server draait en probeer het opnieuw.');
      }
      if (!response.ok) {
        throw new HttpError(response.status);
      }
      if (empty) {
        if (response.status !== 204) throw new Error('Onverwacht antwoord van de server.');
        return {};
      }
      const body: unknown = await response.json().catch(() => null);
      if (body === null) throw new Error('De server gaf een ongeldig antwoord.');
      return body;
    } catch (error) {
      if (controller.signal.aborted) throw new Error('De server antwoordde niet binnen de tijd.');
      throw error;
    } finally {
      clearTimeout(timer);
    }
  }

  async function read(path: string): Promise<Record<string, unknown>> {
    const body = await send(path);
    if (!body || typeof body !== 'object' || Array.isArray(body)) throw new Error('De server gaf een ongeldig antwoord.');
    return body as Record<string, unknown>;
  }
  function validRow(value: unknown, collection: Collection) {
    if (!value || typeof value !== 'object') return false;
    const row = value as Record<string, unknown>;
    return Number.isSafeInteger(row.id) && typeof row.revision === 'number' && Number.isSafeInteger(row.revision) && row.revision > 0
      && ['name', 'labels', 'notes'].every(key => typeof row[key] === 'string')
      && (collection === 'locations' || (Number.isSafeInteger(row.location_id)
        && typeof row.hostname === 'string' && typeof row.ip === 'string'));
  }
  async function list<T extends Location>(collection: Collection): Promise<T[]> {
    const rows = await send('/api/v1/' + collection);
    if (!Array.isArray(rows) || !rows.every(row => validRow(row, collection))) {
      throw new Error('De server gaf een ongeldige inventaris.');
    }
    return rows;
  }
  return {
    locations: () => list<Location>('locations'),
    devices: () => list<Device>('devices'),
    async subnets(locationId: number): Promise<Subnet[]> {
      const rows = await send(`/api/v1/locations/${locationId}/subnets`);
      if (!Array.isArray(rows) || !rows.every(row => validSubnet(row, locationId))) throw new Error('Ongeldige subnetlijst.');
      return rows;
    },
    async saveSubnet(locationId: number, input: SubnetInput, original: Subnet | null) {
      const suffix = original ? `/${original.id}?revision=${original.revision}` : '';
      const row = await send(`/api/v1/locations/${locationId}/subnets${suffix}`, {
        method: original ? 'PUT' : 'POST',
        headers: { 'X-LabPilot-CSRF': '1', 'Content-Type': 'application/json' },
        body: JSON.stringify(input)
      });
      if (!validSubnet(row, locationId) || (original && (row.id !== original.id || row.revision !== original.revision + 1))) throw new Error('Ongeldige subnetregistratie.');
      return row;
    },
    async removeSubnet(row: Subnet) {
      await send(`/api/v1/locations/${row.location_id}/subnets/${row.id}?revision=${row.revision}`, {
        method: 'DELETE', headers: { 'X-LabPilot-CSRF': '1' }
      }, true);
    },
    async addresses(deviceId: number): Promise<Address[]> {
      const rows = await send(`/api/v1/devices/${deviceId}/addresses`);
      if (!Array.isArray(rows) || !rows.every(row => row && Number.isSafeInteger(row.id)
        && Number.isSafeInteger(row.subnet_id) && typeof row.interface === 'string'
        && typeof row.address === 'string')) throw new Error('Ongeldige adreslijst.');
      return rows;
    },
    async assignAddress(deviceId: number, input: AddressInput) {
      await send(`/api/v1/devices/${deviceId}/addresses`, {
        method: 'POST', headers: { 'X-LabPilot-CSRF': '1', 'Content-Type': 'application/json' },
        body: JSON.stringify(input)
      });
    },
    async detachAddress(deviceId: number, addressId: number) {
      await send(`/api/v1/devices/${deviceId}/addresses/${addressId}`, {
        method: 'DELETE', headers: { 'X-LabPilot-CSRF': '1' }
      }, true);
    },
    async services(deviceId: number): Promise<Service[]> {
      const rows = await send(`/api/v1/devices/${deviceId}/services`);
      if (!Array.isArray(rows) || !rows.every(row => validService(row, deviceId))) throw new Error('Ongeldige servicelijst.');
      return rows;
    },
    async saveService(deviceId: number, input: ServiceInput, original: Service | null) {
      const suffix = original === null ? '' : `/${original.id}?revision=${original.revision}`;
      const row = await send(`/api/v1/devices/${deviceId}/services${suffix}`, {
        method: original === null ? 'POST' : 'PUT', headers: { 'X-LabPilot-CSRF': '1', 'Content-Type': 'application/json' },
        body: JSON.stringify(input)
      });
      if (!validService(row, deviceId) || (original !== null && (row.id !== original.id || row.revision !== original.revision + 1))) throw new Error('Ongeldige serviceregistratie.');
      return row;
    },
    async removeService(deviceId: number, row: Service) {
      await send(`/api/v1/devices/${deviceId}/services/${row.id}?revision=${row.revision}`, {
        method: 'DELETE', headers: { 'X-LabPilot-CSRF': '1' }
      }, true);
    },
    async remove(collection: Collection, id: number, revision: number) {
      await send(`/api/v1/${collection}/${id}?revision=${revision}`, {
        method: 'DELETE', headers: { 'X-LabPilot-CSRF': '1' }
      }, true);
    },
    async mutate(collection: Collection, id: number | undefined, data: (Omit<Location, 'id' | 'revision'> | Omit<Device, 'id' | 'revision'>) & { revision?: number }) {
      const row = await send('/api/v1/' + collection + (id === undefined ? '' : '/' + id), {
        method: id === undefined ? 'POST' : 'PUT',
        headers: { 'X-LabPilot-CSRF': '1', 'Content-Type': 'application/json' },
        body: JSON.stringify(data)
      });
      if (!validRow(row, collection)) throw new Error('De server gaf een ongeldige inventaris.');
    },
    async login(username: string, password: string): Promise<void> {
      await send('/api/v1/auth/login', {
        method: 'POST', headers: { 'X-LabPilot-CSRF': '1', 'Content-Type': 'application/json' },
        body: JSON.stringify({ username, password })
      }, true);
    },
    async me(): Promise<Identity> {
      const { username, role } = await read('/api/v1/auth/me');
      if (typeof username !== 'string' || !username || typeof role !== 'string' || !role) {
        throw new Error('De server gaf een ongeldige identiteit.');
      }
      return { username, role };
    },
    async logout(): Promise<void> {
      await send('/api/v1/auth/logout', { method: 'POST', headers: { 'X-LabPilot-CSRF': '1' } }, true);
    },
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
