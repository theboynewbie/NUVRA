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
  let allSites = $state<any[]>([]);
  let uUsername = $state('');
  let uEmail = $state('');
  let uFirst = $state('');
  let uLast = $state('');
  let uPassword = $state('');
  let uRole = $state<'admin' | 'site_manager' | 'user'>('site_manager');
  let uTimezone = $state('UTC');
  let uAssignedSites = $state<string[]>([]);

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
  let editAssignedSites = $state<string[]>([]);
  let savingUser = $state(false);

  // Events
  let events = $state<any[]>([]);
  let eventFilter = $state('');

  // Instance
  let services = $state<any[]>([]);

  // Backups
  let backupCfg = $state<any>({
    enabled: false,
    provider: 'google_drive',
    schedule: '0 2 * * *',
    retention_days: 7,
    excludes: ['*/cache/*', '*/node_modules/*'],
    remote_config: {},
    ftp_enabled: false,
    ftp_protocol: 'ftp',
    ftp_host: '',
    ftp_port: 21,
    ftp_user: '',
    ftp_password: '',
    ftp_path: '/nuvra-backups',
    gdrive_enabled: false,
    gdrive_auth_mode: 'rclone_token',
    gdrive_client_id: '',
    gdrive_client_secret: '',
    gdrive_token_json: '',
    gdrive_path: 'nuvra-backups',
    include_databases: true,
    include_configs: true,
    schedule_frequency: 'daily',
    schedule_time: '02:00',
    schedule_day_of_week: 0,
    schedule_day_of_month: 1,
    selected_domains: [],
  });
  let backupScopeMode = $state<'all' | 'selected'>('all');
  let backupExcludesText = $state('*/cache/*\n*/node_modules/*');
  let backupRuns = $state<any[]>([]);
  let backupSnapshots = $state<any[]>([]);
  let backupBusy = $state(false);
  let backupProgress = $state(0);
  let backupStatusMsg = $state('');
  let backupError = $state('');
  let testingTarget = $state<string | null>(null);
  let loadingSnapshots = $state(false);
  let restoringName = $state<string | null>(null);
  let restoreModalSnap = $state<any | null>(null);
  let restoreManifest = $state<any | null>(null);
  let inspectLoading = $state(false);
  let restoreMode = $state<'all' | 'selected'>('all');
  let selectedRestoreDomains = $state<string[]>([]);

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
        const [uList, sList] = await Promise.all([api('/admin/users'), api('/sites')]);
        users = uList;
        allSites = sList || [];
      } else if (sec === 'events') {
        events = await api('/admin/events');
      } else if (sec === 'instance') {
        const res = await api('/admin/instance');
        services = res.services || [];
      } else if (sec === 'backups') {
        const [bCfg, bRuns, sList] = await Promise.all([
          api('/admin/backups/config'),
          api('/admin/backups/runs'),
          api('/sites'),
        ]);
        backupCfg = bCfg;
        backupRuns = bRuns;
        allSites = sList || [];
        backupExcludesText = (backupCfg.excludes || []).join('\n');
        backupScopeMode = (backupCfg.selected_domains || []).length > 0 ? 'selected' : 'all';
        if (backupCfg.ftp_enabled || backupCfg.gdrive_enabled) {
          refreshSnapshots();
        }
        try {
          const p = await api('/admin/backups/progress');
          if (p?.running) {
            backupBusy = true;
            backupProgress = p.percent || 10;
            backupStatusMsg = p.message || 'Running...';
            startBackupProgressPoll();
          }
        } catch {}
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

  function toggleAssignedSite(list: string[], siteId: string): string[] {
    return list.includes(siteId) ? list.filter((id) => id !== siteId) : [...list, siteId];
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
          assigned_sites: uRole === 'user' ? uAssignedSites : [],
          timezone: uTimezone,
        }),
      });
      uUsername = '';
      uEmail = '';
      uFirst = '';
      uLast = '';
      uPassword = '';
      uAssignedSites = [];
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
    editAssignedSites = Array.isArray(u.assigned_sites) ? [...u.assigned_sites] : [];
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
          assigned_sites: editRole === 'user' ? editAssignedSites : [],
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

  function syncCronFromScheduleUI() {
    const freq = backupCfg.schedule_frequency || 'daily';
    if (freq === 'custom') return;
    const [hhRaw, mmRaw] = String(backupCfg.schedule_time || '02:00').split(':');
    const hh = Math.min(23, Math.max(0, Number(hhRaw) || 0));
    const mm = Math.min(59, Math.max(0, Number(mmRaw) || 0));
    if (freq === 'daily') {
      backupCfg.schedule = `${mm} ${hh} * * *`;
    } else if (freq === 'weekly') {
      const dow = Number(backupCfg.schedule_day_of_week ?? 0);
      backupCfg.schedule = `${mm} ${hh} * * ${dow}`;
    } else if (freq === 'monthly') {
      const dom = Math.min(28, Math.max(1, Number(backupCfg.schedule_day_of_month) || 1));
      backupCfg.schedule = `${mm} ${hh} ${dom} * *`;
    }
  }

  function toggleBackupDomain(domain: string) {
    const cur: string[] = Array.isArray(backupCfg.selected_domains) ? backupCfg.selected_domains : [];
    backupCfg.selected_domains = cur.includes(domain)
      ? cur.filter((d) => d !== domain)
      : [...cur, domain];
  }

  function buildBackupPayload() {
    syncCronFromScheduleUI();
    return {
      ...backupCfg,
      ftp_port: Number(backupCfg.ftp_port) || (backupCfg.ftp_protocol === 'sftp' ? 22 : 21),
      retention_days: Number(backupCfg.retention_days) || 7,
      excludes: backupExcludesText.split('\n').map((s) => s.trim()).filter(Boolean),
      selected_domains: backupScopeMode === 'selected' ? (backupCfg.selected_domains || []) : [],
    };
  }

  async function saveBackupCfg() {
    try {
      backupCfg = await api('/admin/backups/config', {
        method: 'PUT',
        body: JSON.stringify(buildBackupPayload()),
      });
      onNotify('Backup configuration saved');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function testBackupDest(target: 'ftp' | 'gdrive') {
    testingTarget = target;
    try {
      const res = await api('/admin/backups/test', {
        method: 'POST',
        body: JSON.stringify({ target, config: buildBackupPayload() }),
      });
      onNotify(res.message || `${target.toUpperCase()} connection OK`);
    } catch (e: any) {
      onNotify(e.message, true);
    } finally {
      testingTarget = null;
    }
  }

  async function connectGoogleDriveOAuth() {
    try {
      const redirectUri = `${window.location.origin}/api/admin/backups/gdrive/callback`;
      const res = await api('/admin/backups/gdrive/auth-url', {
        method: 'POST',
        body: JSON.stringify({
          client_id: backupCfg.gdrive_client_id,
          client_secret: backupCfg.gdrive_client_secret,
          redirect_uri: redirectUri,
        }),
      });
      const onMsg = async (ev: MessageEvent) => {
        if (ev.data?.type === 'nuvra-gdrive-connected') {
          window.removeEventListener('message', onMsg);
          backupCfg = await api('/admin/backups/config');
          onNotify('Google Drive connected successfully!');
          refreshSnapshots();
        }
      };
      window.addEventListener('message', onMsg);
      window.open(res.auth_url, 'nuvra-gdrive-oauth', 'width=540,height=680');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function refreshSnapshots() {
    loadingSnapshots = true;
    try {
      backupSnapshots = await api('/admin/backups/snapshots');
    } catch (e: any) {
      onNotify(e.message, true);
    } finally {
      loadingSnapshots = false;
    }
  }

  let backupPollTimer: any = null;

  function startBackupProgressPoll(onDone?: () => void) {
    if (backupPollTimer) clearInterval(backupPollTimer);
    backupPollTimer = setInterval(async () => {
      try {
        const p = await api('/admin/backups/progress');
        if (!p) return;
        if (typeof p.percent === 'number') backupProgress = p.percent;
        if (p.message) backupStatusMsg = p.message;
        if (!p.running) {
          clearInterval(backupPollTimer);
          backupPollTimer = null;
          backupBusy = false;
          restoringName = null;
          if (p.error) {
            backupError = p.error;
            onNotify(p.error, true);
          } else {
            backupError = '';
            onNotify(p.message || 'Operation completed');
          }
          backupRuns = await api('/admin/backups/runs').catch(() => backupRuns);
          if (backupCfg.ftp_enabled || backupCfg.gdrive_enabled) {
            refreshSnapshots();
          }
          if (onDone) onDone();
        }
      } catch {}
    }, 800);
  }

  async function runBackupNow() {
    if (backupScopeMode === 'selected' && (!backupCfg.selected_domains || backupCfg.selected_domains.length === 0)) {
      backupError = 'Select at least 1 website to backup';
      onNotify(backupError, true);
      return;
    }
    backupError = '';
    backupBusy = true;
    backupProgress = 5;
    backupStatusMsg = 'Starting background backup...';
    try {
      await api('/admin/backups/config', {
        method: 'PUT',
        body: JSON.stringify(buildBackupPayload()),
      });
      await api('/admin/backups/run', { method: 'POST' });
      startBackupProgressPoll();
    } catch (e: any) {
      backupBusy = false;
      backupError = e.message;
      onNotify(e.message, true);
    }
  }

  async function openRestoreModal(snap: any) {
    restoreModalSnap = snap;
    restoreManifest = null;
    restoreMode = 'all';
    selectedRestoreDomains = [];
    inspectLoading = true;
    try {
      const m = await api('/admin/backups/inspect', {
        method: 'POST',
        body: JSON.stringify({ source: snap.source, snapshot_name: snap.name }),
      });
      restoreManifest = m;
      selectedRestoreDomains = (m?.sites || []).map((e: any) => e.site?.domain).filter(Boolean);
    } catch (e: any) {
      onNotify(e.message, true);
      restoreModalSnap = null;
    } finally {
      inspectLoading = false;
    }
  }

  function toggleRestoreDomain(domain: string) {
    if (selectedRestoreDomains.includes(domain)) {
      selectedRestoreDomains = selectedRestoreDomains.filter((d) => d !== domain);
    } else {
      selectedRestoreDomains = [...selectedRestoreDomains, domain];
    }
  }

  async function restoreSnapshot(snap: any, targetDomains?: string[]) {
    const label =
      targetDomains && targetDomains.length > 0
        ? `${targetDomains.length} selected website(s): ${targetDomains.join(', ')}`
        : 'ALL websites & databases';
    if (!confirm(`Restore ${label} from "${snap.name}" (${snap.source.toUpperCase()})? Existing files/databases with matching names will be overwritten.`)) {
      return;
    }
    restoreModalSnap = null;
    restoringName = snap.name;
    backupError = '';
    backupBusy = true;
    backupProgress = 15;
    backupStatusMsg = `Downloading & restoring ${snap.name}...`;
    try {
      await api('/admin/backups/restore', {
        method: 'POST',
        body: JSON.stringify({
          source: snap.source,
          snapshot_name: snap.name,
          target_domains: targetDomains && targetDomains.length > 0 ? targetDomains : null,
        }),
      });
      startBackupProgressPoll();
    } catch (e: any) {
      restoringName = null;
      backupBusy = false;
      backupError = e.message;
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
        {#if uRole === 'user'}
          <div class="mt-3 rounded-xl border border-slate-200/80 bg-slate-50/70 p-3 dark:border-slate-800 dark:bg-slate-900/50">
            <p class="mb-2 text-xs font-semibold text-slate-600 dark:text-slate-300">
              Assigned Websites ({uAssignedSites.length} selected) — User can only access selected sites
            </p>
            {#if allSites.length === 0}
              <p class="text-xs text-slate-400">No websites created yet.</p>
            {:else}
              <div class="flex flex-wrap gap-2">
                {#each allSites as s}
                  <label class="flex cursor-pointer items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-800">
                    <input
                      type="checkbox"
                      checked={uAssignedSites.includes(s.id)}
                      onchange={() => (uAssignedSites = toggleAssignedSite(uAssignedSites, s.id))}
                    />
                    <span class="font-medium">{s.domain}</span>
                  </label>
                {/each}
              </div>
            {/if}
          </div>
        {/if}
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
                <td class="p-3">
                  <span class="rounded bg-slate-100 px-2 py-0.5 text-xs dark:bg-slate-800">{u.role}</span>
                  {#if u.role === 'user'}
                    <span class="ml-1 text-[11px] text-slate-500">({(u.assigned_sites || []).length} site)</span>
                  {/if}
                </td>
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
              {#if editRole === 'user'}
                <div class="rounded-xl border border-slate-200/80 bg-slate-50/70 p-3 dark:border-slate-800 dark:bg-slate-900/50">
                  <p class="mb-2 text-xs font-semibold text-slate-600 dark:text-slate-300">
                    Assigned Websites ({editAssignedSites.length} selected)
                  </p>
                  {#if allSites.length === 0}
                    <p class="text-xs text-slate-400">No websites created yet.</p>
                  {:else}
                    <div class="flex max-h-36 flex-wrap gap-2 overflow-y-auto">
                      {#each allSites as s}
                        <label class="flex cursor-pointer items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-800">
                          <input
                            type="checkbox"
                            checked={editAssignedSites.includes(s.id)}
                            onchange={() => (editAssignedSites = toggleAssignedSite(editAssignedSites, s.id))}
                          />
                          <span class="font-medium">{s.domain}</span>
                        </label>
                      {/each}
                    </div>
                  {/if}
                </div>
              {/if}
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
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h2 class="text-base font-semibold">Audit Events</h2>
        <div class="flex flex-wrap items-center gap-2">
          <input type="text" placeholder="Filter by action, user, target..." bind:value={eventFilter} class="rounded-xl border border-slate-200 px-3 py-1.5 text-sm dark:border-slate-700 dark:bg-slate-800" />
          <a
            href="/api/admin/events/export?format=csv"
            download="nuvra-audit-events.csv"
            class="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200 dark:hover:bg-slate-700"
          >
            Export CSV
          </a>
          <a
            href="/api/admin/events/export?format=json"
            download="nuvra-audit-events.json"
            class="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200 dark:hover:bg-slate-700"
          >
            Export JSON
          </a>
        </div>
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
      <!-- Header & Schedule -->
      <div class="space-y-4 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 class="text-base font-semibold">Disaster Recovery Backups & Restore (rclone)</h2>
            <p class="mt-0.5 text-xs text-slate-500">Full snapshots of all websites, MariaDB databases, and NGINX/PHP configs to FTP/SFTP and/or Google Drive.</p>
          </div>
          <div class="flex items-center gap-2">
            <button type="button" onclick={saveBackupCfg} class="rounded-xl border border-slate-200 px-4 py-2 text-sm font-medium hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800">Save Config</button>
            <button type="button" disabled={backupBusy} onclick={runBackupNow} class="rounded-xl bg-emerald-600 px-4 py-2 text-sm font-semibold text-white hover:bg-emerald-700 disabled:opacity-50">
              {backupBusy ? `Running (${backupProgress}%)...` : 'Run Full Backup Now'}
            </button>
          </div>
        </div>

        {#if backupError}
          <div class="rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-xs font-medium text-rose-700 dark:border-rose-800/60 dark:bg-rose-950/40 dark:text-rose-300">
            {backupError}
          </div>
        {/if}

        {#if backupBusy}
          <div class="rounded-xl border border-teal-200/80 bg-teal-50/70 p-3.5 dark:border-teal-800/60 dark:bg-teal-950/30">
            <div class="mb-1.5 flex items-center justify-between text-xs font-semibold text-teal-800 dark:text-teal-300">
              <span>{backupStatusMsg || 'Processing...'}</span>
              <span class="tabular-nums">{backupProgress}%</span>
            </div>
            <div class="h-2 w-full overflow-hidden rounded-full bg-teal-100 dark:bg-teal-900/60">
              <div class="h-full rounded-full bg-gradient-to-r from-teal-600 to-emerald-500 transition-all duration-300" style="width: {backupProgress}%"></div>
            </div>
          </div>
        {/if}

        <div class="grid gap-3 md:grid-cols-2 lg:grid-cols-5">
          <div class="flex flex-col justify-center gap-2">
            <label class="flex items-center gap-2 text-sm font-medium">
              <input type="checkbox" bind:checked={backupCfg.enabled} /> Enable Scheduled Backups
            </label>
            <label class="flex items-center gap-2 text-sm font-medium">
              <input type="checkbox" bind:checked={backupCfg.include_databases} /> Include MariaDB SQL Dumps
            </label>
          </div>
          <div>
            <label for="bfreq" class="block text-xs font-medium">Schedule Frequency</label>
            <select id="bfreq" bind:value={backupCfg.schedule_frequency} onchange={syncCronFromScheduleUI} class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800">
              <option value="daily">Harian (Daily)</option>
              <option value="weekly">Mingguan (Weekly)</option>
              <option value="monthly">Bulanan (Monthly)</option>
              <option value="custom">Custom Cron</option>
            </select>
          </div>
          {#if backupCfg.schedule_frequency === 'weekly'}
            <div>
              <label for="bdow" class="block text-xs font-medium">Start Day</label>
              <select id="bdow" bind:value={backupCfg.schedule_day_of_week} onchange={syncCronFromScheduleUI} class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800">
                <option value={1}>Senin (Monday)</option>
                <option value={2}>Selasa (Tuesday)</option>
                <option value={3}>Rabu (Wednesday)</option>
                <option value={4}>Kamis (Thursday)</option>
                <option value={5}>Jumat (Friday)</option>
                <option value={6}>Sabtu (Saturday)</option>
                <option value={0}>Minggu (Sunday)</option>
              </select>
            </div>
          {:else if backupCfg.schedule_frequency === 'monthly'}
            <div>
              <label for="bdom" class="block text-xs font-medium">Day of Month (1–28)</label>
              <input id="bdom" type="number" min="1" max="28" bind:value={backupCfg.schedule_day_of_month} oninput={syncCronFromScheduleUI} class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
            </div>
          {/if}
          {#if backupCfg.schedule_frequency !== 'custom'}
            <div>
              <label for="btime" class="block text-xs font-medium">Start Time (24h HH:MM)</label>
              <input id="btime" type="time" bind:value={backupCfg.schedule_time} oninput={syncCronFromScheduleUI} class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 font-mono text-sm dark:border-slate-700 dark:bg-slate-800" />
            </div>
          {:else}
            <div>
              <label for="bsched" class="block text-xs font-medium">Cron Schedule</label>
              <input id="bsched" type="text" bind:value={backupCfg.schedule} placeholder="0 2 * * *" class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 font-mono text-sm dark:border-slate-700 dark:bg-slate-800" />
            </div>
          {/if}
          <div>
            <label for="bret" class="block text-xs font-medium">Retention (Days)</label>
            <input id="bret" type="number" min="1" bind:value={backupCfg.retention_days} class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          </div>
        </div>
        <p class="text-[11px] text-slate-500">
          Active Cron: <code class="rounded bg-slate-100 px-1.5 py-0.5 font-mono dark:bg-slate-800">{backupCfg.schedule}</code> · Temporary archive in <code class="font-mono">/tmp</code> is deleted automatically right after upload finishes.
        </p>

        <div class="rounded-xl border border-slate-200/80 bg-slate-50/70 p-3.5 dark:border-slate-800 dark:bg-slate-900/50">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span class="text-xs font-semibold text-slate-700 dark:text-slate-200">Websites to Backup</span>
            <div class="flex gap-1.5">
              <button
                type="button"
                onclick={() => {
                  backupScopeMode = 'all';
                  backupCfg.selected_domains = [];
                }}
                class="rounded-lg px-3 py-1 text-xs font-medium {backupScopeMode === 'all' ? 'bg-teal-700 text-white' : 'border border-slate-200 bg-white dark:border-slate-700 dark:bg-slate-800'}"
              >
                All Websites ({allSites.length})
              </button>
              <button
                type="button"
                onclick={() => (backupScopeMode = 'selected')}
                class="rounded-lg px-3 py-1 text-xs font-medium {backupScopeMode === 'selected' ? 'bg-teal-700 text-white' : 'border border-slate-200 bg-white dark:border-slate-700 dark:bg-slate-800'}"
              >
                Select Websites ({(backupCfg.selected_domains || []).length})
              </button>
            </div>
          </div>
          {#if backupScopeMode === 'selected'}
            <div class="mt-2.5">
              {#if allSites.length === 0}
                <p class="text-xs text-slate-400">No websites created yet.</p>
              {:else}
                <div class="flex flex-wrap gap-2">
                  {#each allSites as s}
                    <label class="flex cursor-pointer items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-800">
                      <input
                        type="checkbox"
                        checked={(backupCfg.selected_domains || []).includes(s.domain)}
                        onchange={() => toggleBackupDomain(s.domain)}
                      />
                      <span class="font-medium">{s.domain}</span>
                      <span class="rounded bg-slate-100 px-1 py-0.5 text-[10px] uppercase text-slate-500 dark:bg-slate-700 dark:text-slate-300">{s.site_type}</span>
                    </label>
                  {/each}
                </div>
              {/if}
            </div>
          {/if}
        </div>

        <div>
          <label for="bexcl" class="block text-xs font-medium">Excluded Directories (one per line)</label>
          <textarea id="bexcl" rows="2" bind:value={backupExcludesText} class="mt-1 w-full rounded-xl border border-slate-200 p-2 font-mono text-xs dark:border-slate-700 dark:bg-slate-800"></textarea>
        </div>
      </div>

      <!-- Destinations: FTP/SFTP & Google Drive -->
      <div class="grid gap-4 lg:grid-cols-2">
        <!-- FTP / FTPS / SFTP -->
        <div class="space-y-3 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
          <div class="flex items-center justify-between">
            <label class="flex items-center gap-2 text-sm font-semibold">
              <input type="checkbox" bind:checked={backupCfg.ftp_enabled} />
              FTP / FTPS / SFTP Destination
            </label>
            <button type="button" disabled={testingTarget === 'ftp'} onclick={() => testBackupDest('ftp')} class="rounded-lg border border-slate-200 px-3 py-1.5 text-xs font-medium hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800 disabled:opacity-50">
              {testingTarget === 'ftp' ? 'Testing...' : 'Test Connection'}
            </button>
          </div>
          <div class="grid gap-3 sm:grid-cols-3">
            <div>
              <label for="fproto" class="block text-xs font-medium">Protocol</label>
              <select
                id="fproto"
                bind:value={backupCfg.ftp_protocol}
                onchange={() => {
                  if (backupCfg.ftp_protocol === 'sftp' && backupCfg.ftp_port === 21) backupCfg.ftp_port = 22;
                  else if (backupCfg.ftp_protocol !== 'sftp' && backupCfg.ftp_port === 22) backupCfg.ftp_port = 21;
                }}
                class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800"
              >
                <option value="ftp">FTP</option>
                <option value="ftps">FTPS (TLS)</option>
                <option value="sftp">SFTP (SSH)</option>
              </select>
            </div>
            <div>
              <label for="fhost" class="block text-xs font-medium">Host / IP</label>
              <input id="fhost" type="text" bind:value={backupCfg.ftp_host} placeholder="backup.example.com" class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
            </div>
            <div>
              <label for="fport" class="block text-xs font-medium">Port</label>
              <input id="fport" type="number" bind:value={backupCfg.ftp_port} class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
            </div>
          </div>
          <div class="grid gap-3 sm:grid-cols-2">
            <div>
              <label for="fuser" class="block text-xs font-medium">Username</label>
              <input id="fuser" type="text" bind:value={backupCfg.ftp_user} class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
            </div>
            <div>
              <label for="fpass" class="block text-xs font-medium">Password</label>
              <PasswordInput id="fpass" bind:value={backupCfg.ftp_password} class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
            </div>
          </div>
          <div>
            <label for="fpath" class="block text-xs font-medium">Remote Directory</label>
            <input id="fpath" type="text" bind:value={backupCfg.ftp_path} placeholder="/nuvra-backups" class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 font-mono text-sm dark:border-slate-700 dark:bg-slate-800" />
          </div>
        </div>

        <!-- Google Drive (rclone Token OR OAuth Client ID/Secret) -->
        <div class="space-y-3 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
          <div class="flex items-center justify-between">
            <label class="flex items-center gap-2 text-sm font-semibold">
              <input type="checkbox" bind:checked={backupCfg.gdrive_enabled} />
              Google Drive Destination
              {#if backupCfg.gdrive_token_json?.trim()}
                <span class="rounded-full bg-emerald-100 px-2 py-0.5 text-[10px] font-semibold text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300">Token Ready</span>
              {/if}
            </label>
            <button type="button" disabled={testingTarget === 'gdrive'} onclick={() => testBackupDest('gdrive')} class="rounded-lg border border-slate-200 px-3 py-1.5 text-xs font-medium hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800 disabled:opacity-50">
              {testingTarget === 'gdrive' ? 'Testing...' : 'Test Connection'}
            </button>
          </div>

          <div class="flex gap-2">
            <button
              type="button"
              onclick={() => (backupCfg.gdrive_auth_mode = 'rclone_token')}
              class="rounded-lg px-3 py-1.5 text-xs font-medium {backupCfg.gdrive_auth_mode !== 'oauth' ? 'bg-teal-700 text-white' : 'border border-slate-200 dark:border-slate-700'}"
            >
              rclone Token JSON
            </button>
            <button
              type="button"
              onclick={() => (backupCfg.gdrive_auth_mode = 'oauth')}
              class="rounded-lg px-3 py-1.5 text-xs font-medium {backupCfg.gdrive_auth_mode === 'oauth' ? 'bg-teal-700 text-white' : 'border border-slate-200 dark:border-slate-700'}"
            >
              Google Cloud OAuth2 (Client ID)
            </button>
          </div>

          {#if backupCfg.gdrive_auth_mode === 'oauth'}
            <div class="grid gap-2 sm:grid-cols-2">
              <div>
                <label for="gcid" class="block text-xs font-medium">OAuth Client ID</label>
                <input id="gcid" type="text" bind:value={backupCfg.gdrive_client_id} placeholder="xxxx.apps.googleusercontent.com" class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-xs dark:border-slate-700 dark:bg-slate-800" />
              </div>
              <div>
                <label for="gcsec" class="block text-xs font-medium">OAuth Client Secret</label>
                <PasswordInput id="gcsec" bind:value={backupCfg.gdrive_client_secret} class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-xs dark:border-slate-700 dark:bg-slate-800" />
              </div>
            </div>
            <div class="rounded-xl bg-slate-50 p-2.5 text-[11px] text-slate-600 dark:bg-slate-900 dark:text-slate-400">
              Add this Authorized Redirect URI in Google Cloud Console:<br />
              <code class="select-all font-mono text-teal-700 dark:text-teal-300">{typeof window !== 'undefined' ? window.location.origin : ''}/api/admin/backups/gdrive/callback</code>
            </div>
            <button type="button" onclick={connectGoogleDriveOAuth} class="rounded-xl bg-blue-600 px-4 py-2 text-xs font-semibold text-white hover:bg-blue-700">
              Connect Google Drive via Browser
            </button>
          {:else}
            <p class="text-[11px] text-slate-500">
              Run <code class="rounded bg-slate-100 px-1.5 py-0.5 font-mono dark:bg-slate-800">rclone authorize "drive"</code> on your PC, then paste the JSON token below:
            </p>
            <textarea rows="3" bind:value={backupCfg.gdrive_token_json} placeholder={'{"access_token":"...","refresh_token":"..."}'} class="w-full rounded-xl border border-slate-200 p-2 font-mono text-xs dark:border-slate-700 dark:bg-slate-800"></textarea>
          {/if}

          <div>
            <label for="gpath" class="block text-xs font-medium">Google Drive Folder</label>
            <input id="gpath" type="text" bind:value={backupCfg.gdrive_path} placeholder="nuvra-backups" class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 font-mono text-sm dark:border-slate-700 dark:bg-slate-800" />
          </div>
        </div>
      </div>

      <!-- Remote Snapshots & Restore -->
      <div class="rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <div class="flex items-center justify-between">
          <div>
            <h3 class="text-sm font-semibold">Remote Snapshots & Restore</h3>
            <p class="text-xs text-slate-500">Restore all websites and databases from FTP/SFTP or Google Drive after server failure or migration.</p>
          </div>
          <button type="button" disabled={loadingSnapshots} onclick={refreshSnapshots} class="rounded-xl border border-slate-200 px-3 py-1.5 text-xs font-medium hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800 disabled:opacity-50">
            {loadingSnapshots ? 'Scanning...' : 'Refresh Snapshots'}
          </button>
        </div>
        {#if backupSnapshots.length === 0}
          <p class="mt-3 text-xs text-slate-500">No remote backup snapshots found yet.</p>
        {:else}
          <div class="mt-3 divide-y divide-slate-100 dark:divide-slate-800">
            {#each backupSnapshots as snap}
              <div class="flex flex-wrap items-center justify-between gap-2 py-2.5 text-xs">
                <div class="flex items-center gap-2">
                  <span class="rounded bg-slate-100 px-2 py-0.5 font-mono text-[10px] font-semibold uppercase dark:bg-slate-800">{snap.source}</span>
                  <span class="font-mono font-medium">{snap.name}</span>
                  <span class="text-slate-500">({(snap.size_bytes / 1048576).toFixed(2)} MB)</span>
                </div>
                <div class="flex items-center gap-2">
                  <span class="text-slate-500">{snap.modified_at}</span>
                  <button type="button" disabled={backupBusy} onclick={() => openRestoreModal(snap)} class="rounded-lg border border-slate-200 px-3 py-1 text-xs font-medium hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800 disabled:opacity-50">
                    Select Sites...
                  </button>
                  <button type="button" disabled={backupBusy} onclick={() => restoreSnapshot(snap)} class="rounded-lg bg-amber-600 px-3 py-1 text-xs font-semibold text-white hover:bg-amber-700 disabled:opacity-50">
                    {restoringName === snap.name ? 'Restoring...' : 'Restore All'}
                  </button>
                </div>
              </div>
            {/each}
          </div>
        {/if}
      </div>

      <!-- Backup History -->
      <div class="rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <h3 class="text-sm font-semibold">Backup History</h3>
        {#if backupRuns.length === 0}
          <p class="mt-2 text-xs text-slate-500">No backup runs recorded yet.</p>
        {:else}
          <div class="mt-2 space-y-2">
            {#each backupRuns as r}
              <div class="flex items-center justify-between border-b border-slate-100 pb-2 text-xs dark:border-slate-800">
                <span class="flex items-center gap-2">
                  <span class="rounded px-1.5 py-0.5 text-[10px] font-semibold {r.status === 'success' ? 'bg-emerald-100 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300' : 'bg-rose-100 text-rose-700 dark:bg-rose-950/60 dark:text-rose-300'}">{r.status}</span>
                  <strong>{r.provider}</strong> — {r.message}
                  {#if r.size_bytes > 0}
                    <span class="text-slate-400">({(r.size_bytes / 1048576).toFixed(2)} MB)</span>
                  {/if}
                </span>
                <span class="text-slate-500">{r.finished_at}</span>
              </div>
            {/each}
          </div>
        {/if}
      </div>

      {#if restoreModalSnap}
        <div class="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/60 p-4 backdrop-blur-sm" role="dialog" aria-modal="true">
          <div class="w-full max-w-lg rounded-2xl border border-slate-200 bg-white p-6 shadow-2xl dark:border-slate-800 dark:bg-[#11191D]">
            <div class="flex items-center justify-between border-b border-slate-100 pb-3 dark:border-slate-800">
              <div>
                <h3 class="text-base font-semibold">Restore Snapshot</h3>
                <p class="font-mono text-xs text-slate-500">{restoreModalSnap.name} ({restoreModalSnap.source.toUpperCase()})</p>
              </div>
              <button type="button" onclick={() => (restoreModalSnap = null)} class="rounded-lg border border-slate-200 px-2.5 py-1 text-xs dark:border-slate-700">Close</button>
            </div>

            {#if inspectLoading}
              <p class="py-8 text-center text-sm text-slate-500">Reading website list from snapshot...</p>
            {:else if restoreManifest}
              <div class="mt-4 space-y-3">
                <div class="flex gap-2">
                  <button
                    type="button"
                    onclick={() => (restoreMode = 'all')}
                    class="flex-1 rounded-xl px-3 py-2 text-xs font-semibold {restoreMode === 'all' ? 'bg-teal-700 text-white' : 'border border-slate-200 dark:border-slate-700'}"
                  >
                    Restore Semua Website ({restoreManifest.sites?.length || 0})
                  </button>
                  <button
                    type="button"
                    onclick={() => (restoreMode = 'selected')}
                    class="flex-1 rounded-xl px-3 py-2 text-xs font-semibold {restoreMode === 'selected' ? 'bg-teal-700 text-white' : 'border border-slate-200 dark:border-slate-700'}"
                  >
                    Pilih Website Tertentu
                  </button>
                </div>

                {#if restoreMode === 'selected'}
                  <div class="max-h-64 space-y-1.5 overflow-y-auto rounded-xl border border-slate-200 p-2.5 dark:border-slate-800">
                    {#each restoreManifest.sites || [] as entry}
                      <label class="flex cursor-pointer items-center justify-between rounded-lg px-2.5 py-2 text-xs hover:bg-slate-50 dark:hover:bg-slate-800/60">
                        <span class="flex items-center gap-2.5">
                          <input
                            type="checkbox"
                            checked={selectedRestoreDomains.includes(entry.site.domain)}
                            onchange={() => toggleRestoreDomain(entry.site.domain)}
                          />
                          <span class="font-medium">{entry.site.domain}</span>
                          <span class="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] uppercase dark:bg-slate-800">{entry.site.site_type}</span>
                        </span>
                        <span class="text-[11px] text-slate-500">{entry.has_db_dump ? 'Files + DB' : 'Files only'}</span>
                      </label>
                    {/each}
                  </div>
                {/if}

                <div class="flex justify-end gap-2 border-t border-slate-100 pt-3 dark:border-slate-800">
                  <button type="button" onclick={() => (restoreModalSnap = null)} class="rounded-xl border border-slate-200 px-4 py-2 text-xs font-medium dark:border-slate-700">Cancel</button>
                  <button
                    type="button"
                    disabled={restoreMode === 'selected' && selectedRestoreDomains.length === 0}
                    onclick={() =>
                      restoreSnapshot(
                        restoreModalSnap,
                        restoreMode === 'selected' ? selectedRestoreDomains : undefined
                      )}
                    class="rounded-xl bg-amber-600 px-4 py-2 text-xs font-semibold text-white hover:bg-amber-700 disabled:opacity-50"
                  >
                    {restoreMode === 'all'
                      ? 'Restore All Websites'
                      : `Restore Selected (${selectedRestoreDomains.length})`}
                  </button>
                </div>
              </div>
            {/if}
          </div>
        </div>
      {/if}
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
