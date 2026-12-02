<script lang="ts">
  import { api } from '../api';
  import PasswordInput from './PasswordInput.svelte';

  interface Props {
    serverInfo: any;
    onNotify: (msg: string, isError?: boolean) => void;
  }

  let { serverInfo, onNotify }: Props = $props();

  const sections = [
    { id: 'users', label: 'Users (RBAC)' },
    { id: 'events', label: 'Events' },
    { id: 'instance', label: 'Instance' },
    { id: 'backups', label: 'Backups' },
    { id: 'security', label: 'Security' },
    { id: 'settings', label: 'Settings' },
    { id: 'cloud', label: 'Cloud & Cloudflare' },
  ] as const;

  let active = $state<string>('users');

  // Users
  let users = $state<any[]>([]);
  let uUsername = $state('');
  let uEmail = $state('');
  let uFirst = $state('');
  let uLast = $state('');
  let uPassword = $state('');
  let uRole = $state<'admin' | 'site_manager' | 'user'>('site_manager');
  let uTimezone = $state('UTC');

  // Edit User Modal
  let editingUser = $state<any | null>(null);
  let editUsername = $state('');
  let editEmail = $state('');
  let editFirst = $state('');
  let editLast = $state('');
  let editRole = $state<'admin' | 'site_manager' | 'user'>('site_manager');
  let editTimezone = $state('UTC');
  let editActive = $state(true);
  let editPassword = $state('');
  let savingUser = $state(false);

  // Events
  let events = $state<any[]>([]);
  let eventFilter = $state('');

  // Instance
  let services = $state<any[]>([]);

  // Backups
  let backupCfg = $state<any>({
    enabled: false,
    provider: 'amazon_s3',
    schedule: '0 2 * * *',
    retention_days: 7,
    excludes: ['*/cache/*', '*/node_modules/*'],
    remote_config: {},
  });
  let backupExcludesText = $state('*/cache/*\n*/node_modules/*');
  let backupBucket = $state('');
  let backupRuns = $state<any[]>([]);

  // Security (UFW + Basic Auth)
  let firewallRules = $state<any[]>([]);
  let fwPort = $state('');
  let fwProto = $state('tcp');
  let fwSourceType = $state<'anyone' | 'custom_ip' | 'cloudflare'>('anyone');
  let fwSourceVal = $state('0.0.0.0/0');
  let fwDesc = $state('');

  // Settings + DB Servers
  let settings = $state<any>({
    custom_domain: '',
    custom_domain_ssl: false,
    language: 'en',
    timezone: 'UTC',
    panel_basic_auth_enabled: false,
    panel_basic_auth_user: '',
  });
  let panelBasicPass = $state('');
  let dbServers = $state<any[]>([]);
  let dbsName = $state('');
  let dbsEngine = $state('MySQL 8.0');
  let dbsHost = $state('');
  let dbsPort = $state(3306);
  let dbsUser = $state('');
  let dbsPass = $state('');

  // Cloud
  let cloudCfg = $state<any>({
    cloudflare_enabled: false,
    cloudflare_ips: [],
    cloudflare_last_sync: null,
    provider: 'none',
    metadata_json: '{}',
    snapshots_enabled: false,
  });

  $effect(() => {
    loadSection(active);
  });

  async function loadSection(sec: string) {
    try {
      if (sec === 'users') {
        users = await api('/admin/users');
      } else if (sec === 'events') {
        events = await api('/admin/events');
      } else if (sec === 'instance') {
        const res = await api('/admin/instance');
        services = res.services || [];
      } else if (sec === 'backups') {
        backupCfg = await api('/admin/backups/config');
        backupExcludesText = (backupCfg.excludes || []).join('\n');
        backupBucket = backupCfg.remote_config?.bucket || '';
        backupRuns = await api('/admin/backups/runs');
      } else if (sec === 'security') {
        firewallRules = await api('/admin/firewall');
        settings = await api('/admin/settings');
      } else if (sec === 'settings') {
        settings = await api('/admin/settings');
        dbServers = await api('/admin/db-servers');
      } else if (sec === 'cloud') {
        cloudCfg = await api('/admin/cloud');
      }
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function createUser() {
    try {
      await api('/admin/users', {
        method: 'POST',
        body: JSON.stringify({
          username: uUsername,
          email: uEmail,
          first_name: uFirst,
          last_name: uLast,
          password: uPassword,
          role: uRole,
          timezone: uTimezone,
        }),
      });
      uUsername = '';
      uEmail = '';
      uFirst = '';
      uLast = '';
      uPassword = '';
      await loadSection('users');
      onNotify('Panel user created');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function deleteUser(id: string) {
    try {
      await api(`/admin/users/${id}`, { method: 'DELETE' });
      await loadSection('users');
      onNotify('User deleted');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  function openEditUser(u: any) {
    editingUser = u;
    editUsername = u.username || '';
    editEmail = u.email || '';
    editFirst = u.first_name || '';
    editLast = u.last_name || '';
    editRole = u.role || 'site_manager';
    editTimezone = u.timezone || 'UTC';
    editActive = u.active !== false;
    editPassword = '';
  }

  async function saveEditUser(e: Event) {
    e.preventDefault();
    if (!editingUser) return;
    savingUser = true;
    try {
      await api(`/admin/users/${editingUser.id}`, {
        method: 'PUT',
        body: JSON.stringify({
          username: editUsername,
          email: editEmail,
          first_name: editFirst,
          last_name: editLast,
          role: editRole,
          assigned_sites: editingUser.assigned_sites || [],
          timezone: editTimezone || 'UTC',
          active: editActive,
          password: editPassword || null,
        }),
      });
      editingUser = null;
      editPassword = '';
      await loadSection('users');
      onNotify('Panel user updated');
    } catch (err: any) {
      onNotify(err.message, true);
    } finally {
      savingUser = false;
    }
  }

  async function restartService(name: string) {
    try {
      const res = await api(`/admin/services/${name}/restart`, { method: 'POST' });
      await loadSection('instance');
      onNotify(res.message);
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function rebootServer() {
    if (!confirm('Reboot server now? All active connections will be temporarily interrupted.')) return;
    try {
      const res = await api('/admin/instance/reboot', { method: 'POST' });
      onNotify(res.message);
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function saveBackupCfg() {
    try {
      const payload = {
        ...backupCfg,
        retention_days: Number(backupCfg.retention_days),
        excludes: backupExcludesText.split('\n').map((s) => s.trim()).filter(Boolean),
        remote_config: { ...backupCfg.remote_config, bucket: backupBucket },
      };
      backupCfg = await api('/admin/backups/config', {
        method: 'PUT',
        body: JSON.stringify(payload),
      });
      onNotify('Backup configuration saved');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function runBackupNow() {
    try {
      await api('/admin/backups/run', { method: 'POST' });
      await loadSection('backups');
      onNotify('Backup job completed');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function addFwRule() {
    try {
      await api('/admin/firewall', {
        method: 'POST',
        body: JSON.stringify({
          port_range: fwPort,
          protocol: fwProto,
          source_type: fwSourceType,
          source_value: fwSourceType === 'anyone' ? '0.0.0.0/0' : fwSourceVal,
          description: fwDesc,
        }),
      });
      fwPort = '';
      fwDesc = '';
      await loadSection('security');
      onNotify('Firewall rule added');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function deleteFwRule(id: string) {
    try {
      await api(`/admin/firewall/${id}`, { method: 'DELETE' });
      await loadSection('security');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function saveSettings() {
    try {
      settings = await api('/admin/settings', {
        method: 'PUT',
        body: JSON.stringify({
          ...settings,
          custom_domain: settings.custom_domain || null,
          panel_basic_auth_user: settings.panel_basic_auth_user || null,
          panel_basic_auth_password: panelBasicPass || null,
        }),
      });
      panelBasicPass = '';
      onNotify('Settings saved');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function addDbServer() {
    try {
      await api('/admin/db-servers', {
        method: 'POST',
        body: JSON.stringify({
          name: dbsName,
          engine: dbsEngine,
          host: dbsHost,
          port: Number(dbsPort),
          master_user: dbsUser,
          master_password: dbsPass,
        }),
      });
      dbsName = '';
      dbsHost = '';
      dbsUser = '';
      dbsPass = '';
      await loadSection('settings');
      onNotify('External DB server added');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function deleteDbServer(id: string) {
    try {
      await api(`/admin/db-servers/${id}`, { method: 'DELETE' });
      await loadSection('settings');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function testDbServer(id: string) {
    try {
      const res = await api(`/admin/db-servers/${id}/test`, { method: 'POST' });
      onNotify(res.message);
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function saveCloud() {
    try {
      cloudCfg = await api('/admin/cloud', { method: 'PUT', body: JSON.stringify(cloudCfg) });
      onNotify('Cloud configuration saved');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function syncCloudflare() {
    try {
      cloudCfg = await api('/admin/cloud/cloudflare/sync', { method: 'POST' });
      onNotify(`Synced ${cloudCfg.cloudflare_ips.length} Cloudflare IP ranges`);
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function triggerSnapshot() {
    try {
      const res = await api('/admin/cloud/snapshot', { method: 'POST' });
      onNotify(res.message);
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  const filteredEvents = $derived(
    events.filter(
      (ev) =>
        !eventFilter ||
        ev.action.toLowerCase().includes(eventFilter.toLowerCase()) ||
        ev.username.toLowerCase().includes(eventFilter.toLowerCase()) ||
        ev.target.toLowerCase().includes(eventFilter.toLowerCase())
    )
  );
</script>

<div class="space-y-6">
  <!-- Admin Hero Header -->
  <div class="rounded-2xl bg-gradient-to-br from-[#0B1F24] via-[#0F2D33] to-[#114247] p-6 text-white shadow-lg shadow-slate-900/10">
    <div class="space-y-1.5">
      <div class="text-xs font-semibold uppercase tracking-widest text-teal-300">System Administration</div>
      <h1 class="text-2xl font-bold tracking-tight text-white lg:text-3xl">Admin Area</h1>
      <p class="text-sm text-slate-300">Global server configuration, RBAC users, firewall, backups, and cloud integrations.</p>
    </div>
  </div>

  <!-- Sleek Pill Tab Bar -->
  <div class="flex flex-wrap gap-1.5 rounded-2xl border border-slate-200/80 bg-white p-1.5 shadow-xs dark:border-slate-800 dark:bg-[#11191D]" role="tablist">
    {#each sections as s}
      <button
        type="button"
        role="tab"
        aria-selected={active === s.id}
        onclick={() => (active = s.id)}
        class="rounded-xl px-4 py-2 text-sm font-semibold transition {active === s.id
          ? 'bg-teal-700 text-white shadow-xs'
          : 'text-slate-600 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800'}"
      >
        {s.label}
      </button>
    {/each}
  </div>

  <!-- Users RBAC -->
  {#if active === 'users'}
    <div class="space-y-4">
      <div class="rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <h2 class="text-base font-semibold">Add Panel User</h2>
        <div class="mt-3 grid gap-2 md:grid-cols-4">
          <input type="text" placeholder="Username" bind:value={uUsername} class="rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          <input type="email" placeholder="email@example.com" bind:value={uEmail} class="rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          <input type="text" placeholder="First Name" bind:value={uFirst} class="rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          <input type="text" placeholder="Last Name" bind:value={uLast} class="rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          <PasswordInput bind:value={uPassword} ariaLabel="User Password" class="rounded-xl border border-slate-200 px-3 py-2 text-sm w-full dark:border-slate-700 dark:bg-slate-800" />
          <select bind:value={uRole} class="rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800">
            <option value="admin">Admin</option>
            <option value="site_manager">Site Manager</option>
            <option value="user">User</option>
          </select>
          <input type="text" placeholder="Timezone (UTC)" bind:value={uTimezone} class="rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          <button type="button" onclick={createUser} class="rounded-xl bg-teal-700 px-4 py-2 text-sm font-medium text-white hover:bg-teal-800">Create User</button>
        </div>
      </div>

      <div class="overflow-x-auto rounded-2xl border border-slate-200/80 bg-white shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <table class="w-full text-left text-sm">
          <thead>
            <tr class="border-b border-slate-200 text-xs text-slate-500 dark:border-slate-800">
              <th class="p-3">Username</th>
              <th class="p-3">Email</th>
              <th class="p-3">Role</th>
              <th class="p-3">2FA</th>
              <th class="p-3">Status</th>
              <th class="p-3 text-right">Action</th>
            </tr>
          </thead>
          <tbody>
            {#each users as u}
              <tr class="border-b border-slate-100 dark:border-slate-800/60">
                <td class="p-3 font-medium">{u.username}</td>
                <td class="p-3 text-slate-500">{u.email}</td>
                <td class="p-3"><span class="rounded bg-slate-100 px-2 py-0.5 text-xs dark:bg-slate-800">{u.role}</span></td>
                <td class="p-3 text-xs">{u.totp_enabled ? 'Enabled' : 'Off'}</td>
                <td class="p-3 text-xs">{u.active ? 'Active' : 'Disabled'}</td>
                <td class="p-3 text-right space-x-3">
                  <button type="button" onclick={() => openEditUser(u)} class="text-xs font-medium text-teal-700 hover:underline dark:text-teal-400">Edit</button>
                  <button type="button" onclick={() => deleteUser(u.id)} class="text-xs text-rose-600 hover:underline">Delete</button>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>

      {#if editingUser}
        <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4" role="dialog" aria-modal="true">
          <div class="w-full max-w-lg rounded-xl border border-[#E2E8E9] bg-white p-6 shadow-xl dark:border-slate-800 dark:bg-[#11191D]">
            <div class="flex items-center justify-between">
              <h3 class="text-lg font-bold">Edit Panel User</h3>
              <button type="button" onclick={() => (editingUser = null)} class="text-sm text-slate-400 hover:text-slate-600">Close</button>
            </div>
            <form onsubmit={saveEditUser} class="mt-4 space-y-3">
              <div class="grid gap-3 md:grid-cols-2">
                <div>
                  <label for="edit-u-username" class="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">Username</label>
                  <input id="edit-u-username" type="text" required bind:value={editUsername} class="w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
                </div>
                <div>
                  <label for="edit-u-email" class="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">Email</label>
                  <input id="edit-u-email" type="email" required bind:value={editEmail} class="w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
                </div>
                <div>
                  <label for="edit-u-first" class="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">First Name</label>
                  <input id="edit-u-first" type="text" bind:value={editFirst} class="w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
                </div>
                <div>
                  <label for="edit-u-last" class="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">Last Name</label>
                  <input id="edit-u-last" type="text" bind:value={editLast} class="w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
                </div>
                <div>
                  <label for="edit-u-role" class="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">Role</label>
                  <select id="edit-u-role" bind:value={editRole} class="w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800">
                    <option value="admin">Admin</option>
                    <option value="site_manager">Site Manager</option>
                    <option value="user">User</option>
                  </select>
                </div>
                <div>
                  <label for="edit-u-tz" class="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">Timezone</label>
                  <input id="edit-u-tz" type="text" bind:value={editTimezone} class="w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
                </div>
              </div>
              <div>
                <label for="edit-u-pw" class="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">New Password (leave blank to keep current)</label>
                <PasswordInput
                  id="edit-u-pw"
                  bind:value={editPassword}
                  ariaLabel="New Password"
                  class="w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800"
                />
              </div>
              <label class="flex items-center gap-2 text-sm">
                <input type="checkbox" bind:checked={editActive} />
                <span>Active</span>
              </label>
              <div class="flex justify-end gap-2 pt-2">
                <button type="button" onclick={() => (editingUser = null)} class="rounded-xl border border-slate-200 px-4 py-2 text-sm dark:border-slate-700">Cancel</button>
                <button type="submit" disabled={savingUser} class="rounded-xl bg-teal-700 px-4 py-2 text-sm font-medium text-white hover:bg-teal-800 disabled:opacity-50">
                  {savingUser ? 'Saving...' : 'Save Changes'}
                </button>
              </div>
            </form>
          </div>
        </div>
      {/if}
    </div>

  <!-- Events -->
  {:else if active === 'events'}
    <div class="space-y-3 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
      <div class="flex items-center justify-between gap-2">
        <h2 class="text-base font-semibold">Audit Events</h2>
        <input type="text" placeholder="Filter by action, user, target..." bind:value={eventFilter} class="rounded-xl border border-slate-200 px-3 py-1.5 text-sm dark:border-slate-700 dark:bg-slate-800" />
      </div>
      <div class="overflow-x-auto">
        <table class="w-full text-left text-xs">
          <thead>
            <tr class="border-b border-slate-200 text-slate-500 dark:border-slate-800">
              <th class="py-2">Time</th>
              <th class="py-2">User</th>
              <th class="py-2">Action</th>
              <th class="py-2">Target</th>
              <th class="py-2">Details</th>
            </tr>
          </thead>
          <tbody>
            {#each filteredEvents as ev}
              <tr class="border-b border-slate-100 dark:border-slate-800/60">
                <td class="py-2 text-slate-500">{ev.created_at}</td>
                <td class="py-2 font-medium">{ev.username}</td>
                <td class="py-2 font-mono">{ev.action}</td>
                <td class="py-2">{ev.target}</td>
                <td class="py-2 text-slate-500">{ev.details}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    </div>

  <!-- Instance -->
  {:else if active === 'instance'}
    <div class="space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <div>
          <h2 class="text-base font-semibold">{serverInfo?.hostname || 'Server'}</h2>
          <p class="text-xs text-slate-500">
            OS: {serverInfo?.os_name} | Kernel: {serverInfo?.kernel_version} | Arch: {serverInfo?.arch} | Mode: {serverInfo?.execution_mode}
          </p>
        </div>
        <button type="button" onclick={rebootServer} class="rounded bg-rose-600 px-4 py-2 text-sm font-medium text-white hover:bg-rose-700">Reboot Server</button>
      </div>

      <div class="grid gap-3 md:grid-cols-2 lg:grid-cols-3">
        {#each services as svc}
          <div class="flex items-center justify-between rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
            <div>
              <div class="flex items-center gap-2 font-semibold text-sm">
                <span class="h-2.5 w-2.5 rounded-full {svc.status === 'active' ? 'bg-emerald-500' : 'bg-slate-400'}"></span>
                <span>{svc.display_name}</span>
              </div>
              <div class="mt-1 font-mono text-xs text-slate-500">
                {svc.version === 'not installed' ? 'not installed' : `v${svc.version}`} — {svc.status}
              </div>
            </div>
            <button type="button" onclick={() => restartService(svc.name)} class="rounded-xl border border-slate-200 px-3 py-1.5 text-xs font-medium hover:bg-slate-100 dark:border-slate-700 dark:hover:bg-slate-800">Restart</button>
          </div>
        {/each}
      </div>
    </div>

  <!-- Backups -->
  {:else if active === 'backups'}
    <div class="space-y-4">
      <div class="space-y-4 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <div class="flex items-center justify-between">
          <h2 class="text-base font-semibold">Remote Automated Backups (rclone)</h2>
          <button type="button" onclick={runBackupNow} class="rounded bg-emerald-600 px-4 py-1.5 text-sm font-medium text-white hover:bg-emerald-700">Run Backup Now</button>
        </div>
        <div class="grid gap-3 md:grid-cols-3">
          <label class="flex items-center gap-2 text-sm">
            <input type="checkbox" bind:checked={backupCfg.enabled} /> Enable Scheduled Backups
          </label>
          <div>
            <label for="bprov" class="block text-xs font-medium">Destination Provider</label>
            <select id="bprov" bind:value={backupCfg.provider} class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800">
              <option value="amazon_s3">Amazon S3</option>
              <option value="wasabi">Wasabi</option>
              <option value="digital_ocean_spaces">DigitalOcean Spaces</option>
              <option value="cloudflare_r2">Cloudflare R2</option>
              <option value="s3_compatible">S3-Compatible</option>
              <option value="dropbox">Dropbox</option>
              <option value="google_drive">Google Drive</option>
              <option value="sftp">SFTP</option>
            </select>
          </div>
          <div>
            <label for="bbucket" class="block text-xs font-medium">Bucket / Remote Path</label>
            <input id="bbucket" type="text" bind:value={backupBucket} placeholder="nuvra-backups" class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          </div>
          <div>
            <label for="bsched" class="block text-xs font-medium">Cron Schedule</label>
            <input id="bsched" type="text" bind:value={backupCfg.schedule} class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 font-mono text-sm dark:border-slate-700 dark:bg-slate-800" />
          </div>
          <div>
            <label for="bret" class="block text-xs font-medium">Retention (Days)</label>
            <input id="bret" type="number" bind:value={backupCfg.retention_days} class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          </div>
          <div>
            <label for="bexcl" class="block text-xs font-medium">Excluded Directories</label>
            <textarea id="bexcl" rows="2" bind:value={backupExcludesText} class="mt-1 w-full rounded-xl border border-slate-200 p-2 font-mono text-xs dark:border-slate-700 dark:bg-slate-800"></textarea>
          </div>
        </div>
        <button type="button" onclick={saveBackupCfg} class="rounded-xl bg-teal-700 px-4 py-2 text-sm font-medium text-white">Save Backup Config</button>
      </div>

      <div class="rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <h3 class="text-sm font-semibold">Backup History</h3>
        {#if backupRuns.length === 0}
          <p class="mt-2 text-xs text-slate-500">No backup runs recorded yet.</p>
        {:else}
          <div class="mt-2 space-y-2">
            {#each backupRuns as r}
              <div class="flex items-center justify-between border-b border-slate-100 pb-2 text-xs dark:border-slate-800">
                <span><strong>{r.provider}</strong> — {r.message}</span>
                <span class="text-slate-500">{r.finished_at}</span>
              </div>
            {/each}
          </div>
        {/if}
      </div>
    </div>

  <!-- Security (UFW + Panel Basic Auth) -->
  {:else if active === 'security'}
    <div class="space-y-4">
      <div class="space-y-3 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <h2 class="text-base font-semibold">Firewall (UFW Inbound Rules)</h2>
        <div class="grid gap-2 md:grid-cols-5">
          <input type="text" placeholder="Port / Range (e.g. 8080)" bind:value={fwPort} class="rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          <select bind:value={fwProto} class="rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800">
            <option value="tcp">TCP</option>
            <option value="udp">UDP</option>
          </select>
          <select bind:value={fwSourceType} class="rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800">
            <option value="anyone">Anyone</option>
            <option value="custom_ip">Custom IP</option>
            <option value="cloudflare">Cloudflare IPs</option>
          </select>
          <input type="text" placeholder="Description" bind:value={fwDesc} class="rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          <button type="button" onclick={addFwRule} class="rounded-xl bg-teal-700 px-4 py-2 text-sm font-medium text-white">Add Rule</button>
        </div>
        {#if fwSourceType === 'custom_ip'}
          <input type="text" placeholder="IP or CIDR (e.g. 203.0.113.10/32)" bind:value={fwSourceVal} class="w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
        {/if}

        <table class="w-full text-left text-xs">
          <thead>
            <tr class="border-b border-slate-200 text-slate-500 dark:border-slate-800">
              <th class="py-2">Port</th>
              <th class="py-2">Proto</th>
              <th class="py-2">Source</th>
              <th class="py-2">Description</th>
              <th class="py-2 text-right">Action</th>
            </tr>
          </thead>
          <tbody>
            {#each firewallRules as r}
              <tr class="border-b border-slate-100 dark:border-slate-800/60">
                <td class="py-2 font-mono">{r.port_range}</td>
                <td class="py-2 uppercase">{r.protocol}</td>
                <td class="py-2">{r.source_type} ({r.source_value})</td>
                <td class="py-2">{r.description}</td>
                <td class="py-2 text-right">
                  <button type="button" onclick={() => deleteFwRule(r.id)} class="text-rose-600 hover:underline">Delete</button>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>

      <div class="space-y-3 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <h2 class="text-base font-semibold">NUVRA Panel Basic Authentication</h2>
        <div class="grid gap-3 md:grid-cols-4 md:items-center">
          <label class="flex items-center gap-2 text-sm">
            <input type="checkbox" bind:checked={settings.panel_basic_auth_enabled} /> Enable Basic Auth in front of NUVRA
          </label>
          <input type="text" placeholder="Username" bind:value={settings.panel_basic_auth_user} class="rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          <PasswordInput bind:value={panelBasicPass} ariaLabel="Panel Basic Auth Password" class="w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          <div>
            <button type="button" onclick={saveSettings} class="rounded-xl bg-teal-700 px-4 py-2 text-sm font-medium text-white hover:bg-teal-800">Save</button>
          </div>
        </div>
      </div>
    </div>

  <!-- Settings & DB Servers -->
  {:else if active === 'settings'}
    <div class="space-y-4">
      <div class="space-y-3 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <h2 class="text-base font-semibold">Panel Domain & General Settings</h2>
        <div class="grid gap-3 md:grid-cols-3">
          <div>
            <label for="cdom" class="block text-xs font-medium">Custom Domain</label>
            <input id="cdom" type="text" placeholder="panel.example.com" bind:value={settings.custom_domain} class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          </div>
          <div>
            <label for="lang" class="block text-xs font-medium">Language</label>
            <select id="lang" bind:value={settings.language} class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800">
              <option value="en">English</option>
              <option value="id">Bahasa Indonesia</option>
            </select>
          </div>
          <div>
            <label for="tz" class="block text-xs font-medium">Timezone</label>
            <input id="tz" type="text" bind:value={settings.timezone} class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          </div>
        </div>
        <label class="flex items-center gap-2 text-sm">
          <input type="checkbox" bind:checked={settings.custom_domain_ssl} /> Auto-issue Let's Encrypt SSL for Custom Domain
        </label>
        <button type="button" onclick={saveSettings} class="rounded-xl bg-teal-700 px-4 py-2 text-sm font-medium text-white">Save Settings</button>
      </div>

      <div class="space-y-3 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <h2 class="text-base font-semibold">Database Servers (Local & External RDS)</h2>
        <div class="grid gap-2 md:grid-cols-6">
          <input type="text" placeholder="Name" bind:value={dbsName} class="rounded-xl border border-slate-200 px-2.5 py-1.5 text-sm dark:border-slate-700 dark:bg-slate-800" />
          <input type="text" placeholder="Engine" bind:value={dbsEngine} class="rounded-xl border border-slate-200 px-2.5 py-1.5 text-sm dark:border-slate-700 dark:bg-slate-800" />
          <input type="text" placeholder="Host" bind:value={dbsHost} class="rounded-xl border border-slate-200 px-2.5 py-1.5 text-sm dark:border-slate-700 dark:bg-slate-800" />
          <input type="number" placeholder="Port" bind:value={dbsPort} class="rounded-xl border border-slate-200 px-2.5 py-1.5 text-sm dark:border-slate-700 dark:bg-slate-800" />
          <input type="text" placeholder="Master User" bind:value={dbsUser} class="rounded-xl border border-slate-200 px-2.5 py-1.5 text-sm dark:border-slate-700 dark:bg-slate-800" />
          <PasswordInput bind:value={dbsPass} ariaLabel="Database Master Password" class="rounded-xl border border-slate-200 px-2.5 py-1.5 text-sm w-full dark:border-slate-700 dark:bg-slate-800" />
        </div>
        <button type="button" onclick={addDbServer} class="rounded-xl bg-teal-700 px-3 py-1.5 text-sm text-white">Add External DB Server</button>
        {#each dbServers as ds}
          <div class="flex items-center justify-between rounded-xl border border-slate-200 p-3 text-sm dark:border-slate-800">
            <span><strong>{ds.name}</strong> ({ds.engine}) — <code class="font-mono text-xs">{ds.host}:{ds.port}</code> {ds.is_local ? '[Local]' : '[External]'}</span>
            <div class="flex items-center gap-3">
              <button type="button" onclick={() => testDbServer(ds.id)} class="text-xs font-semibold text-teal-700 hover:underline dark:text-teal-400">Test Connection</button>
              {#if !ds.is_local}
                <button type="button" onclick={() => deleteDbServer(ds.id)} class="text-xs font-medium text-rose-600 hover:underline">Delete</button>
              {/if}
            </div>
          </div>
        {/each}
      </div>
    </div>

  <!-- Cloud & Cloudflare -->
  {:else if active === 'cloud'}
    <div class="grid gap-4 md:grid-cols-2">
      <div class="space-y-3 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <div class="flex items-center justify-between">
          <h2 class="text-base font-semibold">Cloudflare Integration</h2>
          <button type="button" onclick={syncCloudflare} class="rounded bg-amber-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-amber-700">Sync Cloudflare IPs</button>
        </div>
        <p class="text-xs text-slate-500">Restore visitor real IPs in NGINX and allow Cloudflare IP ranges in UFW.</p>
        <div class="text-xs">Last Sync: {cloudCfg.cloudflare_last_sync || 'Never'}</div>
        <div class="max-h-40 overflow-auto rounded bg-slate-100 p-2 font-mono text-xs dark:bg-slate-800">
          {(cloudCfg.cloudflare_ips || []).join('\n')}
        </div>
      </div>

      <div class="space-y-3 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <h2 class="text-base font-semibold">Cloud Provider Features</h2>
        <select bind:value={cloudCfg.provider} class="w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800">
          <option value="none">Generic VPS / Bare Metal</option>
          <option value="aws">Amazon Web Services (AWS EC2 / AMI / Route 53)</option>
          <option value="digital_ocean">DigitalOcean</option>
          <option value="hetzner">Hetzner Cloud</option>
          <option value="vultr">Vultr</option>
          <option value="gcp">Google Cloud Platform (GCP)</option>
          <option value="azure">Microsoft Azure</option>
        </select>
        <label class="flex items-center gap-2 text-sm">
          <input type="checkbox" bind:checked={cloudCfg.snapshots_enabled} /> Enable Automated Cloud Snapshots
        </label>
        <div class="flex gap-2">
          <button type="button" onclick={saveCloud} class="rounded-xl bg-teal-700 px-4 py-2 text-sm text-white">Save Provider</button>
          <button type="button" onclick={triggerSnapshot} class="rounded-xl border border-slate-200 px-4 py-2 text-sm dark:border-slate-700">Create Snapshot Now</button>
        </div>
      </div>
    </div>
  {/if}
</div>
