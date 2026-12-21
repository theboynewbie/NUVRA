<script lang="ts">
  import { api } from '../api';
  import PasswordInput from './PasswordInput.svelte';

  interface Props {
    serverInfo: any;
    section?: string;
    onSectionChange?: (section: string) => void;
    onNotify: (msg: string, isError?: boolean) => void;
  }

  let { serverInfo, section = 'users', onSectionChange, onNotify }: Props = $props();

  const sections = [
    { id: 'users', label: 'Users (RBAC)' },
    { id: 'events', label: 'Events' },
    { id: 'instance', label: 'Instance' },
    { id: 'backups', label: 'Backups' },
    { id: 'security', label: 'Security' },
    { id: 'settings', label: 'Settings' },
    { id: 'cloud', label: 'Cloud & Cloudflare' },
  ] as const;

  let internalActive = $state<string>('users');
  const active = $derived(onSectionChange ? (section || 'users') : internalActive);

  function selectSection(id: string) {
    internalActive = id;
    onSectionChange?.(id);
  }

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
    remotes: [],
    site_schedules: [],
  });
  let backupScopeMode = $state<'all' | 'selected'>('all');
  let backupExcludesText = $state('*/cache/*\n*/node_modules/*');
  let backupRuns = $state<any[]>([]);
  let snapshotSources = $state<{ id: string; name: string; last_success: string; error: string | null }[]>([]);
  let snapshotScanError = $state('');
  let backupSnapshots = $state<any[]>([]);
  let remoteStatuses = $state<any[]>([]);
  let loadingRemoteStatus = $state(false);
  let remoteModal = $state<any | null>(null);
  let backupLogFilter = $state('');
  let backupLogStatus = $state<'all' | 'success' | 'failed'>('all');
  let snapshotFilter = $state('');
  let backupBusy = $state(false);
  let backupProgress = $state(0);
  let backupStatusMsg = $state('');
  let backupError = $state('');
  let backupSuccess = $state('');
  let testingTarget = $state<string | null>(null);
  let loadingSnapshots = $state(false);
  let restoringName = $state<string | null>(null);
  let restoreModalSnap = $state<any | null>(null);
  let restoreManifest = $state<any | null>(null);
  let inspectLoading = $state(false);
  let restoreMode = $state<'all' | 'selected'>('all');
  let selectedRestoreDomains = $state<string[]>([]);
  let serverClockInfo = $state<{ timeLocal: string; timezone: string; ntpSynced: boolean } | null>(null);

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
        backupCfg = {
          ...bCfg,
          remotes: bCfg.remotes || [],
          site_schedules: bCfg.site_schedules || [],
        };
        backupRuns = bRuns;
        allSites = sList || [];
        backupExcludesText = (backupCfg.excludes || []).join('\n');
        syncSiteSchedulesWithSites();
        if ((backupCfg.remotes || []).length > 0 || backupCfg.ftp_enabled || backupCfg.gdrive_enabled) {
          probeRemotes();
          refreshSnapshots();
        }
        try {
          const p = await api('/admin/backups/progress');
          if (p?.server_time_local) {
            serverClockInfo = {
              timeLocal: p.server_time_local,
              timezone: p.server_timezone || 'Local',
              ntpSynced: Boolean(p.ntp_synced),
            };
          }
          if (p?.running) {
            backupBusy = true;
            backupProgress = p.percent || 10;
            backupStatusMsg = p.message || 'Running...';
            startBackupProgressPoll();
          } else if (
            !p?.running &&
            p?.percent === 100 &&
            p?.message &&
            !p?.error &&
            p.message.toLowerCase().includes('restore')
          ) {
            backupSuccess = p.message;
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

  const HOURS_24 = Array.from({ length: 24 }, (_, i) => String(i).padStart(2, '0'));
  const MINUTES_60 = Array.from({ length: 12 }, (_, i) => String(i * 5).padStart(2, '0'));
  const DAYS_ID = [
    { val: 1, short: 'Sen', full: 'Senin' },
    { val: 2, short: 'Sel', full: 'Selasa' },
    { val: 3, short: 'Rab', full: 'Rabu' },
    { val: 4, short: 'Kam', full: 'Kamis' },
    { val: 5, short: 'Jum', full: 'Jumat' },
    { val: 6, short: 'Sab', full: 'Sabtu' },
    { val: 0, short: 'Min', full: 'Minggu' },
  ];

  let schedSearch = $state('');
  let schedStatusFilter = $state<'all' | 'active' | 'inactive'>('all');
  let expandedSchedId = $state<string | null>(null);
  let showBulkPanel = $state(false);
  let bulkFreq = $state<'daily' | 'weekly' | 'monthly'>('weekly');
  let bulkDow = $state(1);
  let bulkDom = $state(1);
  let bulkHour = $state('02');
  let bulkMin = $state('00');
  let bulkRetention = $state(4);
  let bulkIncludeDb = $state(true);
  let bulkRemoteIds = $state<string[]>([]);

  function formatScheduleSummary(s: any): string {
    const time = s.time || '02:00';
    if (s.frequency === 'daily') return `Setiap Hari · ${time}`;
    if (s.frequency === 'monthly') return `Bulanan Tgl ${s.day_of_month || 1} · ${time}`;
    const d = DAYS_ID.find((x) => x.val === Number(s.day_of_week))?.full || 'Senin';
    return `Mingguan · ${d} · ${time}`;
  }

  function retentionUnit(freq: string): string {
    if (freq === 'daily') return 'hari';
    if (freq === 'monthly') return 'bulan';
    return 'minggu';
  }

  function formatRetentionBadge(s: any): string {
    const n = Number(s.retention_count) || 4;
    return `Simpan ${n} ${retentionUnit(s.frequency)}`;
  }

  function toggleBulkRemote(remoteId: string) {
    if (bulkRemoteIds.includes(remoteId)) {
      bulkRemoteIds = bulkRemoteIds.filter((id) => id !== remoteId);
    } else {
      bulkRemoteIds = [...bulkRemoteIds, remoteId];
    }
  }

  function applyBulkSchedule() {
    const time = `${bulkHour}:${bulkMin}`;
    backupCfg.site_schedules = (backupCfg.site_schedules || []).map((s: any) => ({
      ...s,
      frequency: bulkFreq,
      day_of_week: bulkDow,
      day_of_month: Number(bulkDom) || 1,
      time,
      retention_count: Number(bulkRetention) || 4,
      include_databases: bulkIncludeDb,
      remote_ids: bulkRemoteIds.length > 0 ? [...bulkRemoteIds] : s.remote_ids,
    }));
    showBulkPanel = false;
    onNotify('Pengaturan massal diterapkan ke semua website — klik Save Schedules untuk menyimpan');
  }

  function setAllSchedulesEnabled(enabled: boolean) {
    backupCfg.site_schedules = (backupCfg.site_schedules || []).map((s: any) => ({
      ...s,
      enabled,
    }));
  }

  const activeSchedCount = $derived(
    (backupCfg.site_schedules || []).filter((s: any) => s.enabled).length
  );

  const filteredSiteSchedules = $derived(
    (backupCfg.site_schedules || []).filter((s: any) => {
      if (schedStatusFilter === 'active' && !s.enabled) return false;
      if (schedStatusFilter === 'inactive' && s.enabled) return false;
      if (!schedSearch.trim()) return true;
      return (s.domain || '').toLowerCase().includes(schedSearch.trim().toLowerCase());
    })
  );

  function syncSiteSchedulesWithSites() {
    const existing: any[] = backupCfg.site_schedules || [];
    const defaultRemoteIds = (backupCfg.remotes || []).filter((r: any) => r.enabled).map((r: any) => r.id);
    const merged = allSites.map((s: any) => {
      const found = existing.find((x: any) => x.site_id === s.id || x.domain === s.domain);
      if (found) {
        return {
          ...found,
          site_id: s.id,
          domain: s.domain,
          frequency: found.frequency || 'weekly',
          time: found.time || '02:00',
          day_of_week: typeof found.day_of_week === 'number' ? found.day_of_week : 1,
          day_of_month: Number(found.day_of_month) || 1,
          retention_count: Number(found.retention_count) || 4,
          include_databases: found.include_databases !== false,
          remote_ids: Array.isArray(found.remote_ids) ? found.remote_ids : [],
          folder_name: found.folder_name || '',
        };
      }
      return {
        site_id: s.id,
        domain: s.domain,
        enabled: false,
        remote_ids: defaultRemoteIds.slice(0, 1),
        frequency: 'weekly',
        time: '02:00',
        day_of_week: 1,
        day_of_month: 1,
        retention_count: 4,
        include_databases: true,
        folder_name: '',
      };
    });
    backupCfg.site_schedules = merged;
  }

  function getTimeHour(t: string): string {
    return (t || '02:00').split(':')[0]?.padStart(2, '0') || '02';
  }
  function getTimeMin(t: string): string {
    const m = (t || '02:00').split(':')[1]?.padStart(2, '0') || '00';
    return MINUTES_60.includes(m) ? m : '00';
  }
  function setSchedTime(sched: any, hh: string, mm: string) {
    sched.time = `${hh}:${mm}`;
  }

  function toggleSiteRemote(sched: any, remoteId: string) {
    const list: string[] = sched.remote_ids || [];
    if (list.includes(remoteId)) {
      sched.remote_ids = list.filter((id) => id !== remoteId);
    } else {
      sched.remote_ids = [...list, remoteId];
    }
  }

  function formatSizeGB(bytes?: number | null): string {
    if (bytes === null || bytes === undefined) return '-';
    if (bytes >= 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
    if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
    return `${(bytes / 1024).toFixed(0)} KB`;
  }

  function openAddRemoteModal(kind: 'gdrive' | 'ftp') {
    const id = `rem-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`;
    remoteModal = {
      isNew: true,
      id,
      name: kind === 'gdrive' ? `Google Drive ${(backupCfg.remotes || []).filter((r: any) => r.kind === 'gdrive').length + 1}` : `FTP Server ${(backupCfg.remotes || []).filter((r: any) => r.kind === 'ftp').length + 1}`,
      kind,
      enabled: true,
      base_path: 'NUVRA',
      ftp_protocol: 'ftp',
      ftp_host: '',
      ftp_port: 21,
      ftp_user: '',
      ftp_password: '',
      gdrive_auth_mode: 'rclone_token',
      gdrive_client_id: '',
      gdrive_client_secret: '',
      gdrive_token_json: '',
    };
  }

  function openEditRemoteModal(remote: any) {
    remoteModal = { ...remote, isNew: false };
  }

  async function saveRemoteModal() {
    if (!remoteModal) return;
    const { isNew, ...clean } = remoteModal;
    clean.name = (clean.name || '').trim() || (clean.kind === 'gdrive' ? 'Google Drive' : 'FTP Server');
    clean.base_path = (clean.base_path || 'NUVRA').trim() || 'NUVRA';
    clean.ftp_port = Number(clean.ftp_port) || (clean.ftp_protocol === 'sftp' ? 22 : 21);
    const list: any[] = [...(backupCfg.remotes || [])];
    const idx = list.findIndex((r) => r.id === clean.id);
    if (idx >= 0) list[idx] = clean;
    else list.push(clean);
    backupCfg.remotes = list;
    remoteModal = null;
    await saveBackupCfg();
    probeRemotes();
    refreshSnapshots();
  }

  async function deleteRemote(remoteId: string) {
    if (!confirm('Remove this remote storage account?')) return;
    const remaining = (backupCfg.remotes || []).filter((r: any) => r.id !== remoteId);
    backupCfg.remotes = remaining;
    if (remoteId === 'legacy-gdrive' || !remaining.some((r: any) => r.kind === 'gdrive')) {
      backupCfg.gdrive_enabled = false;
      backupCfg.gdrive_auth_mode = 'rclone_token';
      backupCfg.gdrive_client_id = '';
      backupCfg.gdrive_client_secret = '';
      backupCfg.gdrive_token_json = '';
    }
    if (remoteId === 'legacy-ftp' || !remaining.some((r: any) => r.kind === 'ftp')) {
      backupCfg.ftp_enabled = false;
      backupCfg.ftp_host = '';
      backupCfg.ftp_user = '';
      backupCfg.ftp_password = '';
    }
    backupCfg.site_schedules = (backupCfg.site_schedules || []).map((s: any) => ({
      ...s,
      remote_ids: (s.remote_ids || []).filter((id: string) => id !== remoteId),
    }));
    await saveBackupCfg();
    probeRemotes();
    refreshSnapshots();
  }

  async function probeRemotes() {
    loadingRemoteStatus = true;
    try {
      remoteStatuses = await api('/admin/backups/remotes/status');
    } catch {
      remoteStatuses = [];
    } finally {
      loadingRemoteStatus = false;
    }
  }

  function buildBackupPayload() {
    syncCronFromScheduleUI();
    return {
      ...backupCfg,
      ftp_port: Number(backupCfg.ftp_port) || (backupCfg.ftp_protocol === 'sftp' ? 22 : 21),
      retention_days: Number(backupCfg.retention_days) || 7,
      excludes: backupExcludesText.split('\n').map((s) => s.trim()).filter(Boolean),
      selected_domains: backupScopeMode === 'selected' ? (backupCfg.selected_domains || []) : [],
      remotes: (backupCfg.remotes || []).map((r: any) => ({
        ...r,
        ftp_port: Number(r.ftp_port) || (r.ftp_protocol === 'sftp' ? 22 : 21),
      })),
      site_schedules: (backupCfg.site_schedules || []).map((s: any) => ({
        ...s,
        day_of_week: Number(s.day_of_week) || 0,
        day_of_month: Number(s.day_of_month) || 1,
        retention_days: Number(s.retention_days) || 7,
      })),
    };
  }

  async function saveBackupCfg() {
    try {
      const saved = await api('/admin/backups/config', {
        method: 'PUT',
        body: JSON.stringify(buildBackupPayload()),
      });
      backupCfg = {
        ...saved,
        remotes: saved.remotes || [],
        site_schedules: saved.site_schedules || [],
      };
      syncSiteSchedulesWithSites();
      onNotify('Backup configuration saved');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function testBackupDest(target: string, overrideRemote?: any) {
    testingTarget = target;
    try {
      const payload = buildBackupPayload();
      if (overrideRemote) {
        const idx = payload.remotes.findIndex((r: any) => r.id === overrideRemote.id);
        if (idx >= 0) payload.remotes[idx] = { ...overrideRemote };
        else payload.remotes.push({ ...overrideRemote });
      }
      const res = await api('/admin/backups/test', {
        method: 'POST',
        body: JSON.stringify({ target, config: payload }),
      });
      onNotify(res.message || 'Connection OK');
    } catch (e: any) {
      onNotify(e.message, true);
    } finally {
      testingTarget = null;
    }
  }

  async function connectGoogleDriveOAuth(targetRemote?: any) {
    try {
      if (targetRemote) {
        // Ensure remote is persisted before starting OAuth so callback can store token into it
        const { isNew, ...clean } = targetRemote;
        const list: any[] = [...(backupCfg.remotes || [])];
        const idx = list.findIndex((r) => r.id === clean.id);
        if (idx >= 0) list[idx] = clean;
        else list.push(clean);
        backupCfg.remotes = list;
        if (remoteModal && remoteModal.id === clean.id) {
          remoteModal.isNew = false;
        }
        await api('/admin/backups/config', {
          method: 'PUT',
          body: JSON.stringify(buildBackupPayload()),
        });
      }
      const redirectUri = `${window.location.origin}/api/admin/backups/gdrive/callback`;
      const res = await api('/admin/backups/gdrive/auth-url', {
        method: 'POST',
        body: JSON.stringify({
          client_id: targetRemote ? targetRemote.gdrive_client_id : backupCfg.gdrive_client_id,
          client_secret: targetRemote ? targetRemote.gdrive_client_secret : backupCfg.gdrive_client_secret,
          redirect_uri: redirectUri,
          remote_id: targetRemote ? targetRemote.id : null,
        }),
      });
      let handled = false;
      const bc = typeof BroadcastChannel !== 'undefined' ? new BroadcastChannel('nuvra-gdrive-oauth') : null;
      const finishOAuth = async () => {
        if (handled) return;
        handled = true;
        window.removeEventListener('message', onMsg);
        window.removeEventListener('storage', onStorage);
        if (bc) bc.close();
        const refreshed = await api('/admin/backups/config');
        backupCfg = {
          ...refreshed,
          remotes: refreshed.remotes || [],
          site_schedules: refreshed.site_schedules || [],
        };
        syncSiteSchedulesWithSites();
        if (remoteModal && targetRemote && remoteModal.id === targetRemote.id) {
          const updated = (backupCfg.remotes || []).find((r: any) => r.id === targetRemote.id);
          if (updated) remoteModal = { ...updated, isNew: false };
        }
        onNotify('Google Drive connected successfully!');
        probeRemotes();
        refreshSnapshots();
      };
      const onMsg = (ev: MessageEvent) => {
        if (ev.data?.type === 'nuvra-gdrive-connected') finishOAuth();
      };
      const onStorage = (ev: StorageEvent) => {
        if (ev.key === 'nuvra-gdrive-connected') finishOAuth();
      };
      window.addEventListener('message', onMsg);
      window.addEventListener('storage', onStorage);
      if (bc) {
        bc.onmessage = (ev: MessageEvent) => {
          if (ev.data?.type === 'nuvra-gdrive-connected') finishOAuth();
        };
      }
      window.open(res.auth_url, 'nuvra-gdrive-oauth', 'width=540,height=680');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function refreshSnapshots() {
    if (loadingSnapshots) return;
    loadingSnapshots = true;
    snapshotScanError = '';
    try {
      const report = await api('/admin/backups/snapshots?detailed=true');
      backupSnapshots = report.snapshots;
      snapshotSources = report.sources;
    } catch (e: any) {
      backupSnapshots = [];
      snapshotSources = [];
      snapshotScanError = e.message || 'Daftar snapshot tidak dapat dimuat.';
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
            backupSuccess = '';
            onNotify(p.error, true);
          } else {
            backupError = '';
            backupSuccess = p.message || 'Operation completed successfully';
            onNotify(p.message || 'Operation completed');
          }
          backupRuns = await api('/admin/backups/runs').catch(() => backupRuns);
          probeRemotes();
          refreshSnapshots();
          if (onDone) onDone();
        }
      } catch {}
    }, 800);
  }

  async function runBackupNow(siteId?: string, remoteIds?: string[]) {
    backupError = '';
    backupSuccess = '';
    backupBusy = true;
    backupProgress = 5;
    backupStatusMsg = siteId ? 'Starting per-site backup...' : 'Starting batch per-site backup...';
    try {
      await api('/admin/backups/config', {
        method: 'PUT',
        body: JSON.stringify(buildBackupPayload()),
      });
      await api('/admin/backups/run', {
        method: 'POST',
        body: JSON.stringify(siteId ? { site_id: siteId, remote_ids: remoteIds || null } : {}),
      });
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
        body: JSON.stringify({ source: snap.source, snapshot_name: snap.rel_path || snap.name }),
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
        : snap.site_domain || 'ALL websites & databases';
    if (!confirm(`Restore ${label} from "${snap.name}" (${snap.remote_name || snap.source})? Files will be merged. Matching files and database tables can be overwritten. New databases restore recorded users with new passwords. Verify application connection settings after restore.`)) {
      return;
    }
    restoreModalSnap = null;
    restoringName = snap.name;
    backupError = '';
    backupSuccess = '';
    backupBusy = true;
    backupProgress = 2;
    backupStatusMsg = `Preparing download for ${snap.name}...`;
    try {
      await api('/admin/backups/restore', {
        method: 'POST',
        body: JSON.stringify({
          source: snap.source,
          snapshot_name: snap.rel_path || snap.name,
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

  const filteredBackupRuns = $derived(
    backupRuns.filter((r) => {
      if (backupLogStatus !== 'all' && r.status !== backupLogStatus) return false;
      if (!backupLogFilter.trim()) return true;
      const q = backupLogFilter.toLowerCase();
      return (
        (r.provider || '').toLowerCase().includes(q) ||
        (r.message || '').toLowerCase().includes(q) ||
        (r.started_at || '').toLowerCase().includes(q)
      );
    })
  );

  const filteredSnapshots = $derived(
    backupSnapshots.filter((s) => {
      if (!snapshotFilter.trim()) return true;
      const q = snapshotFilter.toLowerCase();
      return (
        (s.name || '').toLowerCase().includes(q) ||
        (s.site_domain || '').toLowerCase().includes(q) ||
        (s.remote_name || '').toLowerCase().includes(q) ||
        (s.rel_path || '').toLowerCase().includes(q)
      );
    })
  );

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
        onclick={() => selectSection(s.id)}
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
      <!-- Top Action Bar & Progress -->
      <div class="space-y-4 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 class="text-base font-semibold">Per-Site Backup & Multi-Remote Storage (rclone)</h2>
            <p class="mt-0.5 text-xs text-slate-500">
              Backup otomatis per website ke folder <code class="rounded bg-slate-100 px-1.5 py-0.5 font-mono dark:bg-slate-800">NUVRA/BACKUP WEB/&lt;domain&gt;/&lt;domain&gt;-YYYY-MM-DD_HHMMSS.tar.gz</code> di multi akun Google Drive atau FTP/SFTP.
            </p>
          </div>
          <div class="flex flex-wrap items-center gap-2">
            <button type="button" onclick={saveBackupCfg} class="rounded-xl border border-slate-200 px-4 py-2 text-sm font-medium hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800">
              Save All Config
            </button>
            <button type="button" disabled={backupBusy} onclick={() => runBackupNow()} class="rounded-xl bg-emerald-600 px-4 py-2 text-sm font-semibold text-white hover:bg-emerald-700 disabled:opacity-50">
              {backupBusy ? `Running (${backupProgress}%)...` : 'Backup All Enabled Now'}
            </button>
          </div>
        </div>

        {#if backupError}
          <div class="rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-xs font-medium text-rose-700 dark:border-rose-800/60 dark:bg-rose-950/40 dark:text-rose-300">
            {backupError}
          </div>
        {/if}

        {#if backupSuccess}
          <div class="flex items-center justify-between gap-3 rounded-xl border border-emerald-200 bg-emerald-50 px-4 py-3 text-xs font-medium text-emerald-800 dark:border-emerald-800/60 dark:bg-emerald-950/40 dark:text-emerald-300">
            <span>✓ {backupSuccess}</span>
            <button type="button" onclick={() => (backupSuccess = '')} class="shrink-0 rounded px-1.5 py-0.5 text-emerald-700 hover:bg-emerald-100 dark:text-emerald-300 dark:hover:bg-emerald-900/50" aria-label="Tutup pesan sukses">✕</button>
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

        <div>
          <label for="bexcl" class="block text-xs font-medium">Excluded Directories (global, one per line)</label>
          <textarea id="bexcl" rows="2" bind:value={backupExcludesText} class="mt-1 w-full rounded-xl border border-slate-200 p-2 font-mono text-xs dark:border-slate-700 dark:bg-slate-800"></textarea>
        </div>
      </div>

      <!-- Card 1: Remote Storage Accounts (Multi Google Drive + FTP/SFTP, Auto-Detected Status) -->
      <div class="space-y-3 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3 class="text-sm font-semibold">Remote Storage Accounts (Google Drive & FTP/SFTP)</h3>
            <p class="text-xs text-slate-500">Tambahkan banyak akun Google Drive atau server FTP/SFTP. Setiap website dapat memakai akun berbeda atau sama.</p>
          </div>
          <div class="flex flex-wrap items-center gap-2">
            <button type="button" disabled={loadingRemoteStatus} onclick={probeRemotes} class="rounded-xl border border-slate-200 px-3 py-1.5 text-xs font-medium hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800 disabled:opacity-50">
              {loadingRemoteStatus ? 'Detecting...' : 'Refresh Storage'}
            </button>
            <button type="button" onclick={() => openAddRemoteModal('gdrive')} class="rounded-xl bg-teal-700 px-3 py-1.5 text-xs font-semibold text-white hover:bg-teal-800">
              + Google Drive
            </button>
            <button type="button" onclick={() => openAddRemoteModal('ftp')} class="rounded-xl border border-teal-700 px-3 py-1.5 text-xs font-semibold text-teal-700 hover:bg-teal-50 dark:border-teal-500 dark:text-teal-300 dark:hover:bg-teal-950/40">
              + FTP / SFTP
            </button>
          </div>
        </div>

        {#if (backupCfg.remotes || []).length === 0}
          <div class="rounded-xl border border-dashed border-slate-300 p-5 text-center text-xs text-slate-500 dark:border-slate-700">
            Belum ada remote storage terdaftar. Klik <strong>+ Google Drive</strong> atau <strong>+ FTP / SFTP</strong> untuk menambahkan tujuan backup.
          </div>
        {:else}
          <div class="grid gap-3 md:grid-cols-2 lg:grid-cols-3">
            {#each backupCfg.remotes || [] as remote}
              {@const st = remoteStatuses.find((x) => x.remote_id === remote.id)}
              <div class="flex flex-col justify-between gap-3 rounded-xl border border-slate-200/90 bg-slate-50/50 p-4 dark:border-slate-800 dark:bg-slate-900/40">
                <div class="space-y-1.5">
                  <div class="flex items-start justify-between gap-2">
                    <div>
                      <div class="flex items-center gap-1.5">
                        <span class="rounded px-1.5 py-0.5 font-mono text-[10px] font-bold uppercase {remote.kind === 'gdrive' ? 'bg-blue-100 text-blue-700 dark:bg-blue-950/70 dark:text-blue-300' : 'bg-amber-100 text-amber-800 dark:bg-amber-950/70 dark:text-amber-300'}">
                          {remote.kind === 'gdrive' ? 'Google Drive' : (remote.ftp_protocol || 'FTP').toUpperCase()}
                        </span>
                        <span class="text-sm font-semibold text-slate-900 dark:text-white">{remote.name}</span>
                      </div>
                      <p class="mt-0.5 font-mono text-[11px] text-slate-500">
                        Folder: {(remote.base_path || 'NUVRA').toUpperCase().includes('BACKUP WEB') ? `${remote.base_path}/<site>` : `${remote.base_path || 'NUVRA'}/BACKUP WEB/<site>`}
                      </p>
                      {#if remote.kind === 'ftp' && remote.ftp_host}
                        <p class="font-mono text-[11px] text-slate-400">{remote.ftp_user}@{remote.ftp_host}:{remote.ftp_port || 21}</p>
                      {/if}
                    </div>
                    <span class="shrink-0 rounded-full px-2 py-0.5 text-[10px] font-semibold {!remote.enabled ? 'bg-slate-200 text-slate-600 dark:bg-slate-800 dark:text-slate-400' : st?.connected ? 'bg-emerald-100 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300' : st && !st.connected ? 'bg-rose-100 text-rose-700 dark:bg-rose-950/60 dark:text-rose-300' : 'bg-slate-100 text-slate-600 dark:bg-slate-800 dark:text-slate-300'}">
                      {#if !remote.enabled}
                        Disabled
                      {:else if st?.connected}
                        Connected
                      {:else if st && !st.connected}
                        Offline
                      {:else}
                        Ready
                      {/if}
                    </span>
                  </div>

                  {#if st?.connected}
                    <div class="rounded-lg bg-white/80 px-2.5 py-1.5 text-[11px] text-slate-600 dark:bg-slate-950/50 dark:text-slate-300">
                      {#if st.total_bytes}
                        <div class="flex justify-between">
                          <span>Used: <strong>{formatSizeGB(st.used_bytes)}</strong> / {formatSizeGB(st.total_bytes)}</span>
                          <span>Free: <strong>{formatSizeGB(st.free_bytes)}</strong></span>
                        </div>
                        <div class="mt-1 h-1.5 w-full overflow-hidden rounded-full bg-slate-200 dark:bg-slate-800">
                          <div class="h-full rounded-full bg-teal-600" style={`width: ${Math.min(100, Math.round(((st.used_bytes || 0) / st.total_bytes) * 100))}%`}></div>
                        </div>
                      {/if}
                      <div class="mt-1 text-slate-500">Snapshots terdeteksi: <strong>{st.snapshot_count}</strong> file</div>
                    </div>
                  {:else if st?.error && remote.enabled}
                    <p class="truncate text-[11px] text-rose-600 dark:text-rose-400" title={st.error}>{st.error}</p>
                  {/if}
                </div>

                <div class="flex items-center justify-end gap-1.5 border-t border-slate-200/70 pt-2.5 dark:border-slate-800">
                  <button type="button" disabled={testingTarget === `remote:${remote.id}`} onclick={() => testBackupDest(`remote:${remote.id}`)} class="rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-[11px] font-medium hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-800 disabled:opacity-50">
                    {testingTarget === `remote:${remote.id}` ? 'Testing...' : 'Test'}
                  </button>
                  <button type="button" onclick={() => openEditRemoteModal(remote)} class="rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-[11px] font-medium hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-800">
                    Edit
                  </button>
                  <button type="button" onclick={() => deleteRemote(remote.id)} class="rounded-lg px-2.5 py-1 text-[11px] font-medium text-rose-600 hover:bg-rose-50 dark:hover:bg-rose-950/40">
                    Delete
                  </button>
                </div>
              </div>
            {/each}
          </div>
        {/if}
      </div>

      <!-- Card 2: Per-Site Backup Schedules -->
      <div class="overflow-hidden rounded-2xl border border-slate-200/80 bg-white shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <!-- Card Header -->
        <div class="flex flex-wrap items-center justify-between gap-3 border-b border-slate-200/80 px-6 py-4 dark:border-slate-800">
          <div class="flex items-center gap-3">
            <div>
              <div class="flex flex-wrap items-center gap-2">
                <h3 class="text-sm font-semibold text-slate-900 dark:text-white">Jadwal Backup Per Website</h3>
                <span class="rounded-full bg-teal-50 px-2.5 py-0.5 text-[11px] font-semibold text-teal-700 dark:bg-teal-950/70 dark:text-teal-300">
                  {activeSchedCount} / {(backupCfg.site_schedules || []).length} Aktif
                </span>
                {#if serverClockInfo}
                  <span class="inline-flex items-center gap-1.5 rounded-full border border-slate-200 bg-slate-50 px-2.5 py-0.5 font-mono text-[11px] text-slate-600 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-300">
                    <span class="h-1.5 w-1.5 rounded-full {serverClockInfo.ntpSynced ? 'bg-emerald-500' : 'bg-amber-500'}"></span>
                    {serverClockInfo.timezone} · {serverClockInfo.timeLocal} · {serverClockInfo.ntpSynced ? 'NTP Synced' : 'Local Clock'}
                  </span>
                {/if}
              </div>
              <p class="mt-0.5 text-xs text-slate-500">Harian, Mingguan (Senin–Minggu), atau Bulanan dalam format 24 jam per website.</p>
            </div>
          </div>
          <div class="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onclick={() => {
                if (!showBulkPanel && bulkRemoteIds.length === 0) {
                  bulkRemoteIds = (backupCfg.remotes || []).filter((r: any) => r.enabled).map((r: any) => r.id).slice(0, 1);
                }
                showBulkPanel = !showBulkPanel;
              }}
              class="rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200 dark:hover:bg-slate-700"
            >
              {showBulkPanel ? 'Tutup Atur Massal' : 'Atur Massal'}
            </button>
            <button type="button" onclick={saveBackupCfg} class="rounded-xl bg-teal-700 px-4 py-1.5 text-xs font-semibold text-white transition hover:bg-teal-800">
              Save Schedules
            </button>
          </div>
        </div>

        <!-- Bulk Apply Drawer -->
        {#if showBulkPanel}
          <div class="border-b border-teal-200/70 bg-teal-50/50 px-6 py-4 dark:border-teal-900/50 dark:bg-teal-950/20">
            <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
              <span class="text-xs font-semibold text-teal-900 dark:text-teal-200">Terapkan Jadwal yang Sama ke Semua Website</span>
              <div class="flex items-center gap-2">
                <button type="button" onclick={() => setAllSchedulesEnabled(true)} class="rounded-lg border border-teal-300 bg-white px-2.5 py-1 text-[11px] font-medium text-teal-700 hover:bg-teal-50 dark:border-teal-800 dark:bg-slate-900 dark:text-teal-300">
                  Aktifkan Semua
                </button>
                <button type="button" onclick={() => setAllSchedulesEnabled(false)} class="rounded-lg border border-slate-300 bg-white px-2.5 py-1 text-[11px] font-medium text-slate-600 hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-300">
                  Nonaktifkan Semua
                </button>
              </div>
            </div>
            <div class="grid gap-3 md:grid-cols-2 lg:grid-cols-12">
              <div class="lg:col-span-3">
                <span class="block text-[11px] font-medium text-slate-600 dark:text-slate-300">Frekuensi</span>
                <div class="mt-1 grid grid-cols-3 gap-1 rounded-lg bg-white p-0.5 border border-slate-200 dark:border-slate-700 dark:bg-slate-900">
                  {#each [['daily', 'Harian'], ['weekly', 'Mingguan'], ['monthly', 'Bulanan']] as [val, lbl]}
                    <button
                      type="button"
                      onclick={() => (bulkFreq = val as any)}
                      class="rounded-md py-1 text-[11px] font-semibold transition {bulkFreq === val ? 'bg-teal-700 text-white' : 'text-slate-600 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800'}"
                    >
                      {lbl}
                    </button>
                  {/each}
                </div>
              </div>
              <div class="lg:col-span-3">
                {#if bulkFreq === 'weekly'}
                  <span class="block text-[11px] font-medium text-slate-600 dark:text-slate-300">Hari</span>
                  <div class="mt-1 flex flex-wrap gap-1">
                    {#each DAYS_ID as d}
                      <button
                        type="button"
                        onclick={() => (bulkDow = d.val)}
                        class="rounded-md px-2 py-1 text-[11px] font-semibold transition {bulkDow === d.val ? 'bg-teal-700 text-white' : 'border border-slate-200 bg-white text-slate-600 hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-300'}"
                      >
                        {d.short}
                      </button>
                    {/each}
                  </div>
                {:else if bulkFreq === 'monthly'}
                  <span class="block text-[11px] font-medium text-slate-600 dark:text-slate-300">Tanggal (1–28)</span>
                  <input type="number" min="1" max="28" bind:value={bulkDom} class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs dark:border-slate-700 dark:bg-slate-900" />
                {:else}
                  <span class="block text-[11px] font-medium text-slate-600 dark:text-slate-300">Hari</span>
                  <div class="mt-1 rounded-lg border border-slate-200/70 bg-white/70 px-2.5 py-1 text-xs text-slate-500 dark:border-slate-700 dark:bg-slate-900/60">Setiap Hari</div>
                {/if}
              </div>
              <div class="lg:col-span-2">
                <span class="block text-[11px] font-medium text-slate-600 dark:text-slate-300">Jam (24 Jam)</span>
                <div class="mt-1 flex items-center gap-1">
                  <select bind:value={bulkHour} class="w-full rounded-lg border border-slate-200 bg-white px-2 py-1 font-mono text-xs dark:border-slate-700 dark:bg-slate-900">
                    {#each HOURS_24 as h}<option value={h}>{h}</option>{/each}
                  </select>
                  <span class="font-mono text-xs font-bold">:</span>
                  <select bind:value={bulkMin} class="w-full rounded-lg border border-slate-200 bg-white px-2 py-1 font-mono text-xs dark:border-slate-700 dark:bg-slate-900">
                    {#each MINUTES_60 as m}<option value={m}>{m}</option>{/each}
                  </select>
                </div>
              </div>
              <div class="lg:col-span-1">
                <span class="block text-[11px] font-medium text-slate-600 dark:text-slate-300">Simpan</span>
                <input type="number" min="1" bind:value={bulkRetention} title={`Simpan berapa ${retentionUnit(bulkFreq)} terakhir (yang paling lawas otomatis terhapus)`} class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2 py-1 text-xs dark:border-slate-700 dark:bg-slate-900" />
              </div>
              <div class="lg:col-span-3">
                <span class="block text-[11px] font-medium text-slate-600 dark:text-slate-300">Tujuan Remote</span>
                <div class="mt-1 flex flex-wrap gap-1">
                  {#each backupCfg.remotes || [] as r}
                    <button
                      type="button"
                      onclick={() => toggleBulkRemote(r.id)}
                      class="rounded-md border px-2 py-1 text-[11px] font-medium transition {bulkRemoteIds.includes(r.id) ? 'border-teal-600 bg-teal-700 text-white' : 'border-slate-200 bg-white text-slate-600 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-300'}"
                    >
                      {r.name}
                    </button>
                  {/each}
                </div>
              </div>
            </div>
            <div class="mt-3 flex flex-wrap items-center justify-between gap-2">
              <label class="flex cursor-pointer items-center gap-2 text-xs text-slate-700 dark:text-slate-300">
                <input type="checkbox" bind:checked={bulkIncludeDb} />
                <span>Sertakan MariaDB SQL Dump</span>
              </label>
              <button type="button" onclick={applyBulkSchedule} class="rounded-lg bg-teal-700 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-teal-800">
                Terapkan ke Semua ({(backupCfg.site_schedules || []).length} Website)
              </button>
            </div>
          </div>
        {/if}

        <!-- Filter Bar -->
        <div class="flex flex-wrap items-center justify-between gap-2 border-b border-slate-100 bg-slate-50/50 px-6 py-2.5 dark:border-slate-800/80 dark:bg-slate-900/30">
          <div class="flex items-center gap-1 rounded-lg border border-slate-200/80 bg-white p-0.5 dark:border-slate-700 dark:bg-slate-800">
            {#each [['all', 'Semua'], ['active', 'Aktif'], ['inactive', 'Nonaktif']] as [k, lbl]}
              <button
                type="button"
                onclick={() => (schedStatusFilter = k as any)}
                class="rounded-md px-2.5 py-1 text-[11px] font-semibold transition {schedStatusFilter === k ? 'bg-slate-900 text-white dark:bg-teal-700' : 'text-slate-600 hover:text-slate-900 dark:text-slate-300'}"
              >
                {lbl}
              </button>
            {/each}
          </div>
          <input
            type="text"
            bind:value={schedSearch}
            placeholder="Cari domain website..."
            class="w-full max-w-xs rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs focus:border-teal-600 focus:outline-none dark:border-slate-700 dark:bg-slate-800"
          />
        </div>

        <!-- Compact Scannable Website Rows -->
        {#if (backupCfg.site_schedules || []).length === 0}
          <div class="p-8 text-center text-xs text-slate-500">Belum ada website yang dibuat.</div>
        {:else if filteredSiteSchedules.length === 0}
          <div class="p-8 text-center text-xs text-slate-500">Tidak ada website yang cocok dengan filter.</div>
        {:else}
          <div class="divide-y divide-slate-100 dark:divide-slate-800/80">
            {#each filteredSiteSchedules as sched}
              {@const isOpen = expandedSchedId === sched.site_id}
              {@const assignedRemotes = (backupCfg.remotes || []).filter((r: any) => (sched.remote_ids || []).includes(r.id))}
              <div class="transition {sched.enabled ? 'border-l-[3px] border-l-teal-600' : 'border-l-[3px] border-l-transparent'}">
                <!-- Summary Row -->
                <div class="flex flex-wrap items-center justify-between gap-3 px-5 py-3 hover:bg-slate-50/70 dark:hover:bg-slate-800/30">
                  <div class="flex min-w-0 flex-1 items-center gap-3">
                    <!-- Toggle Switch -->
                    <button
                      type="button"
                      role="switch"
                      aria-checked={sched.enabled}
                      aria-label={`Toggle auto backup ${sched.domain}`}
                      onclick={() => (sched.enabled = !sched.enabled)}
                      class="relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full transition-colors {sched.enabled ? 'bg-teal-600' : 'bg-slate-300 dark:bg-slate-700'}"
                    >
                      <span class="inline-block h-3.5 w-3.5 transform rounded-full bg-white shadow-xs transition-transform {sched.enabled ? 'translate-x-4.5' : 'translate-x-1'}"></span>
                    </button>

                    <!-- Domain & Summary -->
                    <div class="min-w-0 flex-1">
                      <div class="flex flex-wrap items-center gap-2">
                        <span class="truncate text-sm font-semibold {sched.enabled ? 'text-slate-900 dark:text-white' : 'text-slate-500 dark:text-slate-400'}">
                          {sched.domain}
                        </span>
                        {#if sched.include_databases}
                          <span class="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] font-semibold text-slate-600 dark:bg-slate-800 dark:text-slate-300">+ DB</span>
                        {/if}
                        <span class="rounded-md bg-slate-100/90 px-2 py-0.5 font-mono text-[11px] text-slate-700 dark:bg-slate-800 dark:text-slate-300">
                          {formatScheduleSummary(sched)} · {formatRetentionBadge(sched)}
                        </span>
                      </div>
                      <div class="mt-1 flex flex-wrap items-center gap-1.5">
                        {#if assignedRemotes.length === 0}
                          <span class="text-[11px] font-medium text-amber-600 dark:text-amber-400">Belum ada remote storage dipilih</span>
                        {:else}
                          {#each assignedRemotes as ar}
                            <span class="inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[10px] font-semibold {ar.kind === 'gdrive' ? 'bg-blue-50 text-blue-700 dark:bg-blue-950/60 dark:text-blue-300' : 'bg-amber-50 text-amber-800 dark:bg-amber-950/60 dark:text-amber-300'}">
                              {ar.name}
                            </span>
                          {/each}
                        {/if}
                      </div>
                    </div>
                  </div>

                  <!-- Row Actions -->
                  <div class="flex shrink-0 items-center gap-2">
                    <button
                      type="button"
                      onclick={() => (expandedSchedId = isOpen ? null : sched.site_id)}
                      class="rounded-lg border px-3 py-1.5 text-xs font-medium transition {isOpen ? 'border-teal-600 bg-teal-50 text-teal-800 dark:border-teal-500 dark:bg-teal-950/60 dark:text-teal-200' : 'border-slate-200 bg-white text-slate-700 hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200'}"
                    >
                      {isOpen ? 'Tutup' : 'Atur'}
                    </button>
                    <button
                      type="button"
                      disabled={backupBusy}
                      onclick={() => runBackupNow(sched.site_id, sched.remote_ids)}
                      class="rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-emerald-700 disabled:opacity-50"
                    >
                      Backup Now
                    </button>
                  </div>
                </div>

                <!-- Expanded Config Panel -->
                {#if isOpen}
                  <div class="border-t border-slate-100 bg-slate-50/70 px-6 py-4 dark:border-slate-800 dark:bg-slate-900/40">
                    <div class="grid gap-4 md:grid-cols-2 lg:grid-cols-12">
                      <!-- Remote Storage Selection -->
                      <div class="lg:col-span-4">
                        <span class="block text-[11px] font-semibold text-slate-600 dark:text-slate-300">Tujuan Remote Storage</span>
                        {#if (backupCfg.remotes || []).length === 0}
                          <p class="mt-1.5 text-xs text-amber-600">Tambahkan akun Google Drive / FTP di kartu atas terlebih dahulu.</p>
                        {:else}
                          <div class="mt-1.5 flex flex-wrap gap-1.5">
                            {#each backupCfg.remotes || [] as r}
                              {@const activeRemote = (sched.remote_ids || []).includes(r.id)}
                              <button
                                type="button"
                                onclick={() => toggleSiteRemote(sched, r.id)}
                                class="inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition {activeRemote ? 'border-teal-600 bg-teal-700 text-white' : 'border-slate-200 bg-white text-slate-600 hover:border-slate-300 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-300'}"
                              >
                                <span class="text-[10px] uppercase opacity-75">{r.kind === 'gdrive' ? 'GDrive' : 'FTP'}</span>
                                <span>{r.name}</span>
                              </button>
                            {/each}
                          </div>
                        {/if}
                      </div>

                      <!-- Frequency Segmented Control -->
                      <div class="lg:col-span-3">
                        <span class="block text-[11px] font-semibold text-slate-600 dark:text-slate-300">Frekuensi</span>
                        <div class="mt-1.5 grid grid-cols-3 gap-1 rounded-lg border border-slate-200 bg-white p-0.5 dark:border-slate-700 dark:bg-slate-800">
                          {#each [['daily', 'Harian'], ['weekly', 'Mingguan'], ['monthly', 'Bulanan']] as [val, lbl]}
                            <button
                              type="button"
                              onclick={() => (sched.frequency = val)}
                              class="rounded-md py-1.5 text-xs font-semibold transition {sched.frequency === val ? 'bg-teal-700 text-white' : 'text-slate-600 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-700'}"
                            >
                              {lbl}
                            </button>
                          {/each}
                        </div>
                      </div>

                      <!-- Day Selector -->
                      <div class="lg:col-span-3">
                        {#if sched.frequency === 'weekly'}
                          <span class="block text-[11px] font-semibold text-slate-600 dark:text-slate-300">Hari (Senin–Minggu)</span>
                          <div class="mt-1.5 flex flex-wrap gap-1">
                            {#each DAYS_ID as d}
                              <button
                                type="button"
                                onclick={() => (sched.day_of_week = d.val)}
                                class="rounded-md px-2 py-1.5 text-xs font-semibold transition {Number(sched.day_of_week) === d.val ? 'bg-teal-700 text-white' : 'border border-slate-200 bg-white text-slate-600 hover:bg-slate-100 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-300'}"
                              >
                                {d.short}
                              </button>
                            {/each}
                          </div>
                        {:else if sched.frequency === 'monthly'}
                          <span class="block text-[11px] font-semibold text-slate-600 dark:text-slate-300">Tanggal Setiap Bulan (1–28)</span>
                          <input type="number" min="1" max="28" bind:value={sched.day_of_month} class="mt-1.5 w-full rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-800" />
                        {:else}
                          <span class="block text-[11px] font-semibold text-slate-600 dark:text-slate-300">Hari</span>
                          <div class="mt-1.5 rounded-lg border border-slate-200/70 bg-slate-100 px-3 py-1.5 text-xs text-slate-500 dark:border-slate-700 dark:bg-slate-800/60">Berjalan Setiap Hari</div>
                        {/if}
                      </div>

                      <!-- 24h Time & Retention -->
                      <div class="lg:col-span-2">
                        <span class="block text-[11px] font-semibold text-slate-600 dark:text-slate-300">Jam (24 Jam)</span>
                        <div class="mt-1.5 flex items-center gap-1">
                          <select
                            value={getTimeHour(sched.time)}
                            onchange={(ev) => setSchedTime(sched, (ev.target as HTMLSelectElement).value, getTimeMin(sched.time))}
                            class="w-full rounded-lg border border-slate-200 bg-white px-2 py-1.5 font-mono text-xs dark:border-slate-700 dark:bg-slate-800"
                          >
                            {#each HOURS_24 as h}<option value={h}>{h}</option>{/each}
                          </select>
                          <span class="font-mono text-xs font-bold">:</span>
                          <select
                            value={getTimeMin(sched.time)}
                            onchange={(ev) => setSchedTime(sched, getTimeHour(sched.time), (ev.target as HTMLSelectElement).value)}
                            class="w-full rounded-lg border border-slate-200 bg-white px-2 py-1.5 font-mono text-xs dark:border-slate-700 dark:bg-slate-800"
                          >
                            {#each MINUTES_60 as m}<option value={m}>{m}</option>{/each}
                          </select>
                        </div>
                      </div>
                    </div>

                    <div class="mt-3.5 flex flex-wrap items-center justify-between gap-3 border-t border-slate-200/70 pt-3 dark:border-slate-800">
                      <div class="flex flex-wrap items-center gap-4">
                        <label class="flex cursor-pointer items-center gap-2 text-xs font-medium text-slate-700 dark:text-slate-300">
                          <input type="checkbox" bind:checked={sched.include_databases} />
                          <span>Sertakan MariaDB SQL Dump</span>
                        </label>
                        <label class="flex items-center gap-2 text-xs text-slate-600 dark:text-slate-300">
                          <span>Simpan</span>
                          <input type="number" min="1" bind:value={sched.retention_count} class="w-16 rounded-lg border border-slate-200 bg-white px-2 py-1 text-center font-mono text-xs dark:border-slate-700 dark:bg-slate-800" />
                          <span>{retentionUnit(sched.frequency)} terakhir <span class="text-slate-400">(yang terlawas otomatis terhapus)</span></span>
                        </label>
                      </div>
                      <div class="font-mono text-[11px] text-slate-500 dark:text-slate-400">
                        Path: <span class="text-slate-700 dark:text-slate-200">NUVRA/BACKUP WEB/{sched.domain}/{sched.domain}-YYYY-MM-DD_HHMMSS.tar.gz</span>
                      </div>
                    </div>
                  </div>
                {/if}
              </div>
            {/each}
          </div>
        {/if}
      </div>

      <!-- Card 3: Remote Snapshots & Restore (Auto-Detected from FTP & Google Drive) -->
      <div class="rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3 class="text-sm font-semibold">Remote Snapshots & Restore (Terbaca Otomatis)</h3>
            <p class="text-xs text-slate-500">Daftar file backup yang terdeteksi otomatis dari semua akun Google Drive & FTP/SFTP aktif.</p>
          </div>
          <div class="flex items-center gap-2">
            <input type="text" bind:value={snapshotFilter} placeholder="Filter site / remote..." class="rounded-xl border border-slate-200 px-3 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-800" />
            <button type="button" disabled={loadingSnapshots} onclick={refreshSnapshots} class="rounded-xl border border-slate-200 px-3 py-1.5 text-xs font-medium hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800 disabled:opacity-50">
              {loadingSnapshots ? 'Scanning...' : 'Refresh Snapshots'}
            </button>
          </div>
        </div>
        <div class="mt-3 space-y-1 text-xs" aria-live="polite">
          {#each snapshotSources as source}
            <p class={source.error ? 'text-amber-700 dark:text-amber-300' : 'text-slate-500 dark:text-slate-400'}>
              <strong>{source.name || source.id}</strong> · {source.error ? 'Gagal diperiksa' : 'Berhasil diperiksa'}
              · Terakhir berhasil {source.last_success ? new Date(source.last_success).toLocaleString() : 'belum tercatat'}
            </p>
          {/each}
          {#if snapshotScanError}<p role="alert" class="text-red-600 dark:text-red-400">{snapshotScanError}</p>{/if}
        </div>
        {#if filteredSnapshots.length === 0}
          {#if !snapshotScanError && !loadingSnapshots}
            <p class="mt-3 text-xs text-slate-500">
              {snapshotSources.some(s => s.error) ? 'Daftar belum lengkap. Periksa koneksi tujuan yang gagal lalu coba lagi.' : 'Tidak ada snapshot yang sesuai dengan filter.'}
            </p>
          {/if}
        {:else}
          <div class="mt-3 divide-y divide-slate-100 dark:divide-slate-800">
            {#each filteredSnapshots as snap}
              <div class="flex flex-wrap items-center justify-between gap-2 py-2.5 text-xs">
                <div class="flex flex-wrap items-center gap-2">
                  <span class="rounded px-2 py-0.5 font-mono text-[10px] font-semibold {snap.remote_kind === 'gdrive' ? 'bg-blue-100 text-blue-700 dark:bg-blue-950/60 dark:text-blue-300' : 'bg-amber-100 text-amber-800 dark:bg-amber-950/60 dark:text-amber-300'}">
                    {snap.remote_name || snap.source}
                  </span>
                  {#if snap.site_domain}
                    <span class="rounded bg-teal-50 px-2 py-0.5 text-[11px] font-semibold text-teal-800 dark:bg-teal-950/60 dark:text-teal-300">{snap.site_domain}</span>
                  {/if}
                  <span class="font-mono font-medium">{snap.name}</span>
                  <span class="text-slate-500">({(snap.size_bytes / 1048576).toFixed(2)} MB)</span>
                </div>
                <div class="flex items-center gap-2">
                  <span class="text-slate-500">{snap.modified_at}</span>
                  <button type="button" disabled={backupBusy} onclick={() => openRestoreModal(snap)} class="rounded-lg border border-slate-200 px-3 py-1 text-xs font-medium hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800 disabled:opacity-50">
                    Inspect
                  </button>
                  <button type="button" disabled={backupBusy} onclick={() => restoreSnapshot(snap)} class="rounded-lg bg-amber-600 px-3 py-1 text-xs font-semibold text-white hover:bg-amber-700 disabled:opacity-50">
                    {restoringName === snap.name ? 'Restoring...' : 'Restore'}
                  </button>
                </div>
              </div>
            {/each}
          </div>
        {/if}
      </div>

      <!-- Card 4: Backup History Log -->
      <div class="rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3 class="text-sm font-semibold">History Log Backup</h3>
            <p class="text-xs text-slate-500">Riwayat eksekusi backup manual & terjadwal beserta status, ukuran, dan lokasi tujuan.</p>
          </div>
          <div class="flex items-center gap-2">
            <select bind:value={backupLogStatus} class="rounded-xl border border-slate-200 px-2.5 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-800">
              <option value="all">All Status</option>
              <option value="success">Success</option>
              <option value="failed">Failed</option>
            </select>
            <input type="text" bind:value={backupLogFilter} placeholder="Filter site / remote / pesan..." class="rounded-xl border border-slate-200 px-3 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-800" />
          </div>
        </div>
        {#if filteredBackupRuns.length === 0}
          <p class="mt-3 text-xs text-slate-500">Belum ada riwayat log backup.</p>
        {:else}
          <div class="mt-3 overflow-x-auto">
            <table class="w-full text-left text-xs">
              <thead>
                <tr class="border-b border-slate-200 text-slate-500 dark:border-slate-800">
                  <th class="py-2 pr-3">Status</th>
                  <th class="py-2 pr-3">Site & Target</th>
                  <th class="py-2 pr-3">Size</th>
                  <th class="py-2 pr-3">Detail</th>
                  <th class="py-2">Finished</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-slate-100 dark:divide-slate-800/60">
                {#each filteredBackupRuns as r}
                  <tr>
                    <td class="py-2 pr-3">
                      <span class="rounded px-1.5 py-0.5 text-[10px] font-semibold uppercase {r.status === 'success' ? 'bg-emerald-100 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300' : 'bg-rose-100 text-rose-700 dark:bg-rose-950/60 dark:text-rose-300'}">{r.status}</span>
                    </td>
                    <td class="py-2 pr-3 font-medium">{r.provider}</td>
                    <td class="py-2 pr-3 font-mono text-slate-500">{r.size_bytes > 0 ? `${(r.size_bytes / 1048576).toFixed(2)} MB` : '-'}</td>
                    <td class="py-2 pr-3 text-slate-600 dark:text-slate-300">{r.message}</td>
                    <td class="py-2 font-mono text-[11px] text-slate-500">{r.finished_at}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}
      </div>

      <!-- Modal: Add / Edit Remote Storage -->
      {#if remoteModal}
        <div class="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/60 p-4 backdrop-blur-sm" role="dialog" aria-modal="true">
          <div class="w-full max-w-lg space-y-4 rounded-2xl border border-slate-200 bg-white p-6 shadow-2xl dark:border-slate-800 dark:bg-[#11191D]">
            <div class="flex items-center justify-between border-b border-slate-100 pb-3 dark:border-slate-800">
              <h3 class="text-base font-semibold">
                {remoteModal.isNew ? 'Tambah' : 'Edit'} {remoteModal.kind === 'gdrive' ? 'Akun Google Drive (rclone)' : 'Remote FTP / FTPS / SFTP'}
              </h3>
              <button type="button" onclick={() => (remoteModal = null)} class="rounded-lg border border-slate-200 px-2.5 py-1 text-xs dark:border-slate-700">Close</button>
            </div>

            <div class="space-y-3">
              <div class="grid gap-3 sm:grid-cols-2">
                <div>
                  <label for="rname" class="block text-xs font-medium">Nama Akun / Label</label>
                  <input id="rname" type="text" bind:value={remoteModal.name} placeholder="Mis. GDrive LPPM / FTP Kantor" class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
                </div>
                <div>
                  <label for="rbase" class="block text-xs font-medium">Root Folder Remote</label>
                  <input id="rbase" type="text" bind:value={remoteModal.base_path} placeholder="NUVRA" class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 font-mono text-sm dark:border-slate-700 dark:bg-slate-800" />
                </div>
              </div>
              <label class="flex items-center gap-2 text-xs font-medium">
                <input type="checkbox" bind:checked={remoteModal.enabled} /> Aktifkan remote storage ini
              </label>

              {#if remoteModal.kind === 'ftp'}
                <div class="grid gap-3 sm:grid-cols-3">
                  <div>
                    <label for="rfproto" class="block text-xs font-medium">Protocol</label>
                    <select
                      id="rfproto"
                      bind:value={remoteModal.ftp_protocol}
                      onchange={() => {
                        if (remoteModal.ftp_protocol === 'sftp' && remoteModal.ftp_port === 21) remoteModal.ftp_port = 22;
                        else if (remoteModal.ftp_protocol !== 'sftp' && remoteModal.ftp_port === 22) remoteModal.ftp_port = 21;
                      }}
                      class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800"
                    >
                      <option value="ftp">FTP</option>
                      <option value="ftps">FTPS (TLS)</option>
                      <option value="sftp">SFTP (SSH)</option>
                    </select>
                  </div>
                  <div>
                    <label for="rfhost" class="block text-xs font-medium">Host / IP</label>
                    <input id="rfhost" type="text" bind:value={remoteModal.ftp_host} placeholder="backup.example.com" class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
                  </div>
                  <div>
                    <label for="rfport" class="block text-xs font-medium">Port</label>
                    <input id="rfport" type="number" bind:value={remoteModal.ftp_port} class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
                  </div>
                </div>
                <div class="grid gap-3 sm:grid-cols-2">
                  <div>
                    <label for="rfuser" class="block text-xs font-medium">Username</label>
                    <input id="rfuser" type="text" bind:value={remoteModal.ftp_user} class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
                  </div>
                  <div>
                    <label for="rfpass" class="block text-xs font-medium">Password</label>
                    <PasswordInput id="rfpass" bind:value={remoteModal.ftp_password} class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
                  </div>
                </div>
              {:else}
                <div class="flex gap-2">
                  <button
                    type="button"
                    onclick={() => (remoteModal.gdrive_auth_mode = 'rclone_token')}
                    class="rounded-lg px-3 py-1.5 text-xs font-medium {remoteModal.gdrive_auth_mode !== 'oauth' ? 'bg-teal-700 text-white' : 'border border-slate-200 dark:border-slate-700'}"
                  >
                    rclone Token JSON
                  </button>
                  <button
                    type="button"
                    onclick={() => (remoteModal.gdrive_auth_mode = 'oauth')}
                    class="rounded-lg px-3 py-1.5 text-xs font-medium {remoteModal.gdrive_auth_mode === 'oauth' ? 'bg-teal-700 text-white' : 'border border-slate-200 dark:border-slate-700'}"
                  >
                    Google Cloud OAuth2
                  </button>
                </div>

                {#if remoteModal.gdrive_auth_mode === 'oauth'}
                  <div class="grid gap-2 sm:grid-cols-2">
                    <div>
                      <label for="rgcid" class="block text-xs font-medium">OAuth Client ID</label>
                      <input id="rgcid" type="text" bind:value={remoteModal.gdrive_client_id} placeholder="xxxx.apps.googleusercontent.com" class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-xs dark:border-slate-700 dark:bg-slate-800" />
                    </div>
                    <div>
                      <label for="rgcsec" class="block text-xs font-medium">OAuth Client Secret</label>
                      <PasswordInput id="rgcsec" bind:value={remoteModal.gdrive_client_secret} class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-xs dark:border-slate-700 dark:bg-slate-800" />
                    </div>
                  </div>
                  <div class="rounded-xl bg-slate-50 p-2.5 text-[11px] text-slate-600 dark:bg-slate-900 dark:text-slate-400">
                    Authorized Redirect URI:<br />
                    <code class="select-all font-mono text-teal-700 dark:text-teal-300">{typeof window !== 'undefined' ? window.location.origin : ''}/api/admin/backups/gdrive/callback</code>
                  </div>
                  <button type="button" onclick={() => connectGoogleDriveOAuth(remoteModal)} class="rounded-xl bg-blue-600 px-4 py-2 text-xs font-semibold text-white hover:bg-blue-700">
                    Connect Google Account via Browser
                  </button>
                {:else}
                  <p class="text-[11px] text-slate-500">
                    Jalankan <code class="rounded bg-slate-100 px-1.5 py-0.5 font-mono dark:bg-slate-800">rclone authorize "drive"</code> di PC Anda (login dengan akun Google yang diinginkan), lalu tempel JSON token di bawah:
                  </p>
                  <textarea rows="3" bind:value={remoteModal.gdrive_token_json} placeholder={'{"access_token":"...","refresh_token":"..."}'} class="w-full rounded-xl border border-slate-200 p-2 font-mono text-xs dark:border-slate-700 dark:bg-slate-800"></textarea>
                {/if}
              {/if}
            </div>

            <div class="flex items-center justify-between border-t border-slate-100 pt-3 dark:border-slate-800">
              <button type="button" disabled={testingTarget === `remote:${remoteModal.id}`} onclick={() => testBackupDest(`remote:${remoteModal.id}`, remoteModal)} class="rounded-xl border border-slate-200 px-3.5 py-2 text-xs font-medium hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800 disabled:opacity-50">
                {testingTarget === `remote:${remoteModal.id}` ? 'Testing...' : 'Test Connection'}
              </button>
              <div class="flex gap-2">
                <button type="button" onclick={() => (remoteModal = null)} class="rounded-xl border border-slate-200 px-4 py-2 text-xs font-medium dark:border-slate-700">Cancel</button>
                <button type="button" onclick={saveRemoteModal} class="rounded-xl bg-teal-700 px-4 py-2 text-xs font-semibold text-white hover:bg-teal-800">Save Remote</button>
              </div>
            </div>
          </div>
        </div>
      {/if}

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
                        <span class="text-[11px] text-slate-500">{entry.has_db_dump ? (entry.has_files ? 'Files + ' : '') + (entry.dumps?.length || 1) + ' DB' : 'Files only'}</span>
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
