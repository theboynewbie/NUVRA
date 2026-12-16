<script lang="ts">
  import { untrack, tick } from 'svelte';
  import { api, apiUploadChunked, getToken } from '../api';
  import PasswordInput from './PasswordInput.svelte';

  interface Props {
    site: any;
    isAdmin?: boolean;
    tab?: string;
    onTabChange?: (tab: string) => void;
    onBack: () => void;
    onNotify: (msg: string, isError?: boolean) => void;
    onSiteUpdated: (site: any) => void;
  }

  let { site, isAdmin = false, tab = 'vhost', onTabChange, onBack, onNotify, onSiteUpdated }: Props = $props();

  const tabs = [
    { id: 'vhost', label: 'Vhost' },
    { id: 'settings', label: 'Settings' },
    { id: 'databases', label: 'Databases' },
    { id: 'ssl', label: 'SSL/TLS' },
    { id: 'security', label: 'Security' },
    { id: 'ssh', label: 'SSH / FTP' },
    { id: 'files', label: 'File Manager' },
    { id: 'crons', label: 'Cron Jobs' },
    { id: 'varnish', label: 'Varnish Cache' },
    { id: 'logs', label: 'Logs' },
  ] as const;

  let internalActiveTab = $state<string>('vhost');
  const activeTab = $derived(onTabChange ? (tab || 'vhost') : internalActiveTab);

  function selectTab(id: string) {
    internalActiveTab = id;
    onTabChange?.(id);
  }
  let busy = $state(false);

  // App keys the component by site ID. Keep drafts stable during background refreshes.
  const initialSite = untrack(() => site);
  // 1. Vhost
  let vhostContent = $state(initialSite.vhost_content || '');
  let http3Enabled = $state(Boolean(initialSite.http3_enabled));

  // 2. Settings
  let aliasesText = $state((initialSite.aliases || []).join(', '));
  let appPort = $state(initialSite.app_port || 3000);
  let proxyUrl = $state(initialSite.proxy_url || '');
  let runtimeVersion = $state(initialSite.runtime_version || (initialSite.site_type === 'python' ? '3.14' : '22'));
  let phpSettings = $state(
    initialSite.php_settings
      ? { ...initialSite.php_settings }
      : {
          version: '8.4',
          memory_limit: '256M',
          max_execution_time: 60,
          max_input_time: 60,
          max_input_vars: 1000,
          post_max_size: '64M',
          upload_max_filesize: '64M',
          additional_ini: '',
          fpm_settings: 'pm = dynamic\npm.max_children = 10\npm.start_servers = 2\npm.min_spare_servers = 1\npm.max_spare_servers = 3',
        }
  );

  // 3. Databases
  let databases = $state<any[]>([]);
  let showAddDbModal = $state(false);
  let showAddDbUserModal = $state(false);
  let newDbName = $state('');
  let dbServers = $state<{ id: string; name: string; is_local: boolean }[]>([]);
  let dbServerId = $state('');
  let newDbUser = $state('');
  let newDbPass = $state('');
  let addDbUserTarget = $state('');
  let extraDbUsername = $state('');
  let extraDbPassword = $state('');
  let extraDbPriv = $state<'read_write' | 'read_only'>('read_write');
  let importDbModal = $state<{ id: string; name: string } | null>(null);
  let importDbMode = $state<'upload' | 'existing'>('upload');
  let importDbFile = $state<File | null>(null);
  let importDbExistingPath = $state('');
  let importDbFilesList = $state<any[]>([]);
  let importingDb = $state(false);
  let importDbPhase = $state('');
  let importDbProgress = $state(0);
  let importDbAbortCtrl = $state<AbortController | null>(null);
  const dbUserRows = $derived(
    databases.flatMap((db) =>
      (db.users || []).map((u: any) => ({
        ...u,
        dbId: db.id,
        dbName: db.name,
      }))
    )
  );

  // 4. SSL
  let certs = $state<any[]>([]);
  let importCert = $state('');
  let importKey = $state('');
  let importChain = $state('');

  // 5. Security
  let secBasicEnabled = $state(Boolean(initialSite.security?.basic_auth_enabled));
  let secBasicUser = $state(initialSite.security?.basic_auth_user || '');
  let secBasicPass = $state('');
  let ipBlockText = $state((initialSite.security?.ip_blocklist || []).join('\n'));
  let botBlockText = $state((initialSite.security?.bot_blocklist || []).join('\n'));

  // 6. SSH / FTP
  let sshUsers = $state<any[]>([]);
  let ftpUsers = $state<any[]>([]);
  let newSshUser = $state('');
  let newSshPass = $state('');
  let newSshKey = $state('');
  let keyTargetSshId = $state('');
  let newFtpUser = $state('');
  let newFtpPass = $state('');
  let newFtpDir = $state('/');

  // 7. File Manager
  let currentDir = $state('');
  let fileEntries = $state<any[]>([]);
  let fileSearch = $state('');
  let selectedFilePath = $state<string | null>(null);
  let selectedPaths = $state<string[]>([]);
  let editingFile = $state<{ path: string; content: string } | null>(null);
  let showAddMenu = $state(false);
  let showNewFileModal = $state(false);
  let showNewFolderModal = $state(false);
  let uploadingFiles = $state(false);
  let uploadProgress = $state<number | null>(null);
  let uploadLabel = $state('');
  let uploadDetail = $state('');
  let uploadAbortCtrl = $state<AbortController | null>(null);
  let fileUploadInput = $state<HTMLInputElement | null>(null);
  let newFolderName = $state('');
  let newFileName = $state('');

  // Tree state
  let treeDirs = $state<Record<string, any[]>>({});
  let expandedDirs = $state<Record<string, boolean>>({ '': true });

  // Context menu & clipboard
  let contextMenu = $state<{ x: number; y: number; item: any | null } | null>(null);
  let fileClipboard = $state<{ mode: 'copy' | 'cut'; items: any[] } | null>(null);

  // Modals: Rename, Chmod, Delete
  let renameModal = $state<{ item: any; newName: string } | null>(null);
  let chmodModal = $state<{ item: any; mode: string; recursive: boolean } | null>(null);
  let deleteModal = $state<{ item?: any; items?: any[] } | null>(null);

  let filteredFileEntries = $derived(
    fileSearch.trim()
      ? fileEntries.filter((e) => e.name.toLowerCase().includes(fileSearch.trim().toLowerCase()))
      : fileEntries
  );

  let allFilteredSelected = $derived(
    filteredFileEntries.length > 0 && filteredFileEntries.every((e) => selectedPaths.includes(e.path))
  );

  let someFilteredSelected = $derived(
    !allFilteredSelected && filteredFileEntries.some((e) => selectedPaths.includes(e.path))
  );

  function formatBytes(bytes: number): string {
    if (!bytes || bytes < 1024) return `${bytes || 0} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  }

  function formatFileDate(iso: string): string {
    if (!iso) return '-';
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return iso;
    return d.toLocaleString(undefined, {
      month: 'short',
      day: 'numeric',
      hour: '2-digit',
      minute: '2-digit',
      hour12: false,
    });
  }

  // 8. Crons
  let crons = $state<any[]>([]);
  let cronPreset = $state('0 * * * *');
  let cronCommand = $state('');

  // 9. Varnish
  let varnishCfg = $state(
    initialSite.varnish
      ? { ...initialSite.varnish }
      : { enabled: false, cache_lifetime: 3600, excluded_params: ['utm_source'], excludes: ['/wp-admin'] }
  );
  const initialCache = untrack(() => varnishCfg);
  let varnishExParamsText = $state((initialCache.excluded_params || []).join(', '));
  let varnishExcludesText = $state((initialCache.excludes || []).join('\n'));
  let purgeTarget = $state('all');

  // 10. Logs
  let logType = $state('nginx_access');
  let logFilter = $state('');
  let logContent = $state('');

  $effect(() => {
    loadTabData(activeTab);
  });

  async function loadTabData(tab: string) {
    try {
      if (tab === 'databases') {
        databases = await api(`/sites/${site.id}/databases`);
        if (isAdmin) dbServers = await api('/admin/db-servers');
      } else if (tab === 'ssl') {
        certs = await api(`/sites/${site.id}/ssl`);
      } else if (tab === 'ssh') {
        sshUsers = await api(`/sites/${site.id}/ssh`);
        ftpUsers = await api(`/sites/${site.id}/ftp`);
      } else if (tab === 'files') {
        await refreshFiles();
      } else if (tab === 'crons') {
        crons = await api(`/sites/${site.id}/crons`);
      } else if (tab === 'logs') {
        const res = await api(`/sites/${site.id}/logs?type=${logType}&q=${encodeURIComponent(logFilter)}`);
        logContent = res.content || '';
      }
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function refreshGeneratedVhost() {
    const latest = await api(`/sites/${site.id}/vhost`);
    if (vhostContent === site.vhost_content) vhostContent = latest.vhost_content;
    onSiteUpdated({ ...site, ...latest });
  }

  async function saveVhost(reset = false) {
    if (reset && !confirm('Replace the current Vhost with the default template? Copy your custom settings first.')) return;
    busy = true;
    try {
      const res = await api(`/sites/${site.id}/vhost`, {
        method: 'PUT',
        body: JSON.stringify({ reset_template: reset, vhost_content: vhostContent, http3_enabled: http3Enabled }),
      });
      onSiteUpdated(res.site);
      vhostContent = res.site.vhost_content;
      onNotify(res.message || 'Vhost saved and NGINX reloaded');
    } catch (e: any) {
      onNotify(e.message, true);
    } finally {
      busy = false;
    }
  }

  async function saveSettings() {
    busy = true;
    try {
      const payload: any = {
        aliases: aliasesText.split(',').map((s: string) => s.trim()).filter(Boolean),
        http3_enabled: http3Enabled,
        app_port: Number(appPort) || null,
        proxy_url: proxyUrl || null,
        runtime_version: runtimeVersion || null,
      };
      if (site.site_type === 'php' || site.site_type === 'wordpress') {
        payload.php_settings = {
          ...phpSettings,
          max_execution_time: Number(phpSettings.max_execution_time),
          max_input_time: Number(phpSettings.max_input_time),
          max_input_vars: Number(phpSettings.max_input_vars),
        };
      }
      const updated = await api(`/sites/${site.id}/settings`, {
        method: 'PUT',
        body: JSON.stringify(payload),
      });
      vhostContent = updated.vhost_content;
      onSiteUpdated(updated);
      onNotify('Site settings updated');
    } catch (e: any) {
      onNotify(e.message, true);
    } finally {
      busy = false;
    }
  }

  async function createDb(e?: Event) {
    e?.preventDefault();
    try {
      await api(`/sites/${site.id}/databases`, {
        method: 'POST',
        body: JSON.stringify({ db_server_id: dbServerId || null, name: newDbName, username: newDbUser, password: newDbPass }),
      });
      newDbName = '';
      dbServerId = '';
      newDbUser = '';
      newDbPass = '';
      showAddDbModal = false;
      await loadTabData('databases');
      onNotify('Database created');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function removeDb(dbId: string) {
    try {
      await api(`/sites/${site.id}/databases/${dbId}`, { method: 'DELETE' });
      await loadTabData('databases');
      onNotify('Database deleted');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function addDbUser(e?: Event) {
    e?.preventDefault();
    if (!addDbUserTarget) return;
    try {
      await api(`/sites/${site.id}/databases/${addDbUserTarget}/users`, {
        method: 'POST',
        body: JSON.stringify({ username: extraDbUsername, password: extraDbPassword, privilege: extraDbPriv }),
      });
      showAddDbUserModal = false;
      addDbUserTarget = '';
      extraDbUsername = '';
      extraDbPassword = '';
      await loadTabData('databases');
      onNotify('Database user added');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function removeDbUser(dbId: string, userId: string) {
    try {
      await api(`/sites/${site.id}/databases/${dbId}/users/${userId}`, { method: 'DELETE' });
      await loadTabData('databases');
      onNotify('Database user deleted');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function openImportDbModal(db: { id: string; name: string }) {
    importDbModal = db;
    importDbMode = 'upload';
    importDbFile = null;
    importDbExistingPath = '';
    importDbPhase = '';
    importDbProgress = 0;
    try {
      const entries = await api<any[]>(`/sites/${site.id}/files?path=`);
      importDbFilesList = (entries || []).filter(
        (f) => !f.is_dir && /\.(sql|sql\.gz|gz|zip)$/i.test(f.name)
      );
    } catch {
      importDbFilesList = [];
    }
  }

  function cancelImportDb() {
    importDbAbortCtrl?.abort();
  }

  async function runImportDb(e: Event) {
    e.preventDefault();
    if (!importDbModal || importingDb) return;
    const targetDb = importDbModal;
    importingDb = true;
    importDbProgress = 0;
    let uploadedTempRel = '';
    try {
      let relPath = importDbExistingPath.trim();
      let deleteAfter = false;

      if (importDbMode === 'upload') {
        if (!importDbFile) {
          onNotify('Please select a .sql, .sql.gz, or .zip file', true);
          importingDb = false;
          return;
        }
        const f = importDbFile;
        const extMatch = f.name.toLowerCase().match(/\.(sql\.gz|sql|gz|zip)$/);
        const ext = extMatch ? extMatch[1] : 'sql';
        const tempName = `.nuvra-import-${Date.now()}.${ext}`;
        const renamedFile = new File([f], tempName, { type: f.type });
        const ctrl = new AbortController();
        importDbAbortCtrl = ctrl;
        importDbPhase = `Uploading ${f.name}...`;
        await apiUploadChunked(
          site.id,
          '',
          renamedFile,
          (p) => {
            importDbProgress = Math.round(p.percent * 0.5);
            importDbPhase = p.retrying
              ? `Uploading ${f.name} (${formatBytes(p.loadedBytes)} / ${formatBytes(p.totalBytes)}) — retry ${p.retrying}/5...`
              : `Uploading ${f.name} (${formatBytes(p.loadedBytes)} / ${formatBytes(p.totalBytes)})`;
          },
          ctrl.signal
        );
        importDbAbortCtrl = null;
        uploadedTempRel = tempName;
        relPath = tempName;
        deleteAfter = true;
      } else if (!relPath) {
        onNotify('Please enter or select a SQL file path in site root', true);
        importingDb = false;
        return;
      }

      importDbPhase = `Starting import into ${targetDb.name}...`;
      importDbProgress = importDbMode === 'upload' ? 50 : 5;
      const startRes = await api<{ job_id?: string; message?: string }>(
        `/sites/${site.id}/databases/${targetDb.id}/import`,
        {
          method: 'POST',
          body: JSON.stringify({ file: relPath, delete_after: deleteAfter, async_job: true }),
        }
      );

      if (startRes.job_id) {
        const jobId = startRes.job_id;
        while (true) {
          await new Promise((r) => setTimeout(r, 900));
          const st = await api<{ status: string; percent: number; message: string }>(
            `/sites/${site.id}/databases/import-progress/${encodeURIComponent(jobId)}`
          );
          if (importDbMode === 'upload') {
            importDbProgress = 50 + Math.round((st.percent || 0) * 0.5);
          } else {
            importDbProgress = st.percent || 0;
          }
          importDbPhase = st.message || 'Importing SQL...';
          if (st.status === 'done') {
            break;
          }
          if (st.status === 'error') {
            throw new Error(st.message || 'Database import failed');
          }
        }
      }

      importDbProgress = 100;
      onNotify(`Imported SQL into ${targetDb.name}`);
      importDbModal = null;
    } catch (err: any) {
      if (err?.name === 'AbortError') {
        onNotify('Database import upload cancelled', true);
      } else {
        onNotify(err?.message || 'Database import failed', true);
      }
      if (uploadedTempRel) {
        api(`/sites/${site.id}/files?path=${encodeURIComponent(uploadedTempRel)}`, {
          method: 'DELETE',
        }).catch(() => {});
      }
    } finally {
      importingDb = false;
      importDbAbortCtrl = null;
    }
  }

  async function exportDb(dbId: string) {
    try {
      const res = await api(`/sites/${site.id}/databases/${dbId}/export`, { method: 'POST' });
      onNotify(`Exported to ${res.file} in site root`);
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function openPhpMyAdmin(dbId: string, readOnly = false) {
    try {
      const res = await api(`/sites/${site.id}/databases/${dbId}/phpmyadmin`, {
        method: 'POST',
        body: JSON.stringify({ read_only: readOnly }),
      });
      window.open(res.url, '_blank', 'noopener');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function issueLetsEncrypt() {
    busy = true;
    try {
      await api(`/sites/${site.id}/ssl/letsencrypt`, { method: 'POST' });
      await loadTabData('ssl');
      await refreshGeneratedVhost();
      onNotify("Let's Encrypt certificate issued");
    } catch (e: any) {
      onNotify(e.message, true);
    } finally {
      busy = false;
    }
  }

  async function importCustomSsl() {
    try {
      await api(`/sites/${site.id}/ssl/import`, {
        method: 'POST',
        body: JSON.stringify({ cert_pem: importCert, key_pem: importKey, chain_pem: importChain || null }),
      });
      importCert = '';
      importKey = '';
      importChain = '';
      await loadTabData('ssl');
      await refreshGeneratedVhost();
      onNotify('Custom SSL certificate imported');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function saveSecurity() {
    try {
      await api(`/sites/${site.id}/security`, {
        method: 'PUT',
        body: JSON.stringify({
          basic_auth_enabled: secBasicEnabled,
          basic_auth_user: secBasicUser || null,
          basic_auth_password: secBasicPass || null,
          ip_blocklist: ipBlockText.split('\n').map((s: string) => s.trim()).filter(Boolean),
          bot_blocklist: botBlockText.split('\n').map((s: string) => s.trim()).filter(Boolean),
        }),
      });
      secBasicPass = '';
      await refreshGeneratedVhost();
      onNotify('Site security rules updated');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function addSshUser() {
    try {
      await api(`/sites/${site.id}/ssh`, {
        method: 'POST',
        body: JSON.stringify({ username: newSshUser, password: newSshPass }),
      });
      newSshUser = '';
      newSshPass = '';
      await loadTabData('ssh');
      onNotify('SSH user created');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function addSshKey(sshId: string) {
    try {
      await api(`/sites/${site.id}/ssh/${sshId}/keys`, {
        method: 'POST',
        body: JSON.stringify({ public_key: newSshKey }),
      });
      newSshKey = '';
      keyTargetSshId = '';
      await loadTabData('ssh');
      onNotify('SSH public key added');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function addFtpUser() {
    try {
      await api(`/sites/${site.id}/ftp`, {
        method: 'POST',
        body: JSON.stringify({ username: newFtpUser, password: newFtpPass, directory: newFtpDir }),
      });
      newFtpUser = '';
      newFtpPass = '';
      await loadTabData('ssh');
      onNotify('FTP user created');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function fetchDirList(dirPath: string): Promise<any[]> {
    const list = await api(`/sites/${site.id}/files?path=${encodeURIComponent(dirPath)}`);
    treeDirs = { ...treeDirs, [dirPath]: list.filter((e: any) => e.is_dir) };
    return list;
  }

  async function refreshFiles() {
    const list = await fetchDirList(currentDir);
    fileEntries = list;
    const valid = new Set(list.map((e: any) => e.path));
    selectedPaths = selectedPaths.filter((p) => valid.has(p));
    if (currentDir !== '' && !treeDirs['']) {
      await fetchDirList('');
    }
  }

  async function toggleTreeDir(dirPath: string) {
    const next = !expandedDirs[dirPath];
    expandedDirs = { ...expandedDirs, [dirPath]: next };
    if (next && !treeDirs[dirPath]) {
      try {
        await fetchDirList(dirPath);
      } catch (e: any) {
        onNotify(e.message, true);
      }
    }
  }

  async function openDir(path: string) {
    currentDir = path;
    selectedFilePath = null;
    selectedPaths = [];
    editingFile = null;
    contextMenu = null;
    if (path) {
      const parts = path.split('/');
      let acc = '';
      const nextExpanded: Record<string, boolean> = { ...expandedDirs, '': true };
      for (const p of parts) {
        acc = acc ? `${acc}/${p}` : p;
        nextExpanded[acc] = true;
      }
      expandedDirs = nextExpanded;
    }
    await loadTabData('files');
  }

  async function openFile(path: string) {
    try {
      const res = await api(`/sites/${site.id}/files/content?path=${encodeURIComponent(path)}`);
      editingFile = { path: res.path, content: res.content };
      contextMenu = null;
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function downloadItem(path: string) {
    contextMenu = null;
    try {
      const res = await api(`/sites/${site.id}/files/download-ticket`, {
        method: 'POST',
        body: JSON.stringify({ path }),
      });
      const a = document.createElement('a');
      a.href = `/api/sites/${site.id}/files/download?path=${encodeURIComponent(path)}&ticket=${encodeURIComponent(res.ticket)}`;
      a.download = path.split('/').pop() || 'download';
      document.body.appendChild(a);
      a.click();
      a.remove();
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function saveEditingFile() {
    if (!editingFile) return;
    try {
      await api(`/sites/${site.id}/files/content`, {
        method: 'PUT',
        body: JSON.stringify(editingFile),
      });
      onNotify(`Saved ${editingFile.path}`);
      editingFile = null;
      await refreshFiles();
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function createFolder(e?: Event) {
    e?.preventDefault();
    if (!newFolderName.trim()) return;
    const p = currentDir ? `${currentDir}/${newFolderName.trim()}` : newFolderName.trim();
    try {
      await api(`/sites/${site.id}/files/mkdir`, { method: 'POST', body: JSON.stringify({ path: p }) });
      newFolderName = '';
      showNewFolderModal = false;
      await refreshFiles();
      onNotify('Folder created');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function createEmptyFile(e?: Event) {
    e?.preventDefault();
    if (!newFileName.trim()) return;
    const p = currentDir ? `${currentDir}/${newFileName.trim()}` : newFileName.trim();
    try {
      await api(`/sites/${site.id}/files/content`, { method: 'PUT', body: JSON.stringify({ path: p, content: '' }) });
      newFileName = '';
      showNewFileModal = false;
      await refreshFiles();
      onNotify('File created');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  function cancelUpload() {
    uploadAbortCtrl?.abort();
  }

  async function uploadFiles(e: Event) {
    const input = e.target as HTMLInputElement;
    if (!input.files?.length) return;
    const files = Array.from(input.files);
    const totalAllBytes = files.reduce((acc, f) => acc + f.size, 0);
    const ctrl = new AbortController();
    uploadAbortCtrl = ctrl;
    uploadingFiles = true;
    uploadProgress = 0;
    uploadLabel = files.length === 1 ? files[0].name : `${files.length} files`;
    uploadDetail = `0 B / ${formatBytes(totalAllBytes)}`;
    let uploadedSoFar = 0;
    try {
      for (let i = 0; i < files.length; i++) {
        const f = files[i];
        if (files.length > 1) {
          uploadLabel = `${f.name} (${i + 1}/${files.length})`;
        }
        await apiUploadChunked(
          site.id,
          currentDir,
          f,
          (p) => {
            const combinedLoaded = Math.min(totalAllBytes, uploadedSoFar + p.loadedBytes);
            uploadProgress =
              totalAllBytes > 0
                ? Math.min(100, Math.round((combinedLoaded / totalAllBytes) * 100))
                : p.percent;
            uploadDetail = p.retrying
              ? `${formatBytes(combinedLoaded)} / ${formatBytes(totalAllBytes)} — reconnecting (retry ${p.retrying}/5)...`
              : `${formatBytes(combinedLoaded)} / ${formatBytes(totalAllBytes)}`;
          },
          ctrl.signal
        );
        uploadedSoFar += f.size;
      }
      uploadProgress = 100;
      await refreshFiles();
      onNotify(files.length === 1 ? `Uploaded ${files[0].name}` : `${files.length} files uploaded`);
    } catch (err: any) {
      if (err?.name === 'AbortError') {
        onNotify('Upload cancelled', true);
      } else {
        onNotify(err?.message || 'Upload failed', true);
      }
    } finally {
      uploadingFiles = false;
      uploadProgress = null;
      uploadLabel = '';
      uploadDetail = '';
      uploadAbortCtrl = null;
      input.value = '';
    }
  }

  function openContextMenu(e: MouseEvent, item: any | null) {
    e.preventDefault();
    e.stopPropagation();
    if (item) selectedFilePath = item.path;
    const menuW = 224;
    const menuH = item ? 320 : 180;
    const x = Math.min(e.clientX, window.innerWidth - menuW - 12);
    const y = Math.min(e.clientY, window.innerHeight - menuH - 12);
    contextMenu = { x: Math.max(8, x), y: Math.max(8, y), item };
  }

  function copyItem(item: any) {
    fileClipboard = { mode: 'copy', items: [item] };
    contextMenu = null;
    onNotify(`Copied "${item.name}" to clipboard`);
  }

  function cutItem(item: any) {
    fileClipboard = { mode: 'cut', items: [item] };
    contextMenu = null;
    onNotify(`Cut "${item.name}" to clipboard`);
  }

  function copySelected() {
    const items = fileEntries.filter((e) => selectedPaths.includes(e.path));
    if (items.length === 0) return;
    fileClipboard = { mode: 'copy', items };
    contextMenu = null;
    onNotify(items.length === 1 ? `Copied "${items[0].name}" to clipboard` : `Copied ${items.length} items to clipboard`);
  }

  function cutSelected() {
    const items = fileEntries.filter((e) => selectedPaths.includes(e.path));
    if (items.length === 0) return;
    fileClipboard = { mode: 'cut', items };
    contextMenu = null;
    onNotify(items.length === 1 ? `Cut "${items[0].name}" to clipboard` : `Cut ${items.length} items to clipboard`);
  }

  async function pasteItem() {
    if (!fileClipboard || fileClipboard.items.length === 0) return;
    const { mode, items } = fileClipboard;
    contextMenu = null;
    let processed = 0;

    try {
      for (const item of items) {
        const baseName = item.name;
        let targetPath = currentDir ? `${currentDir}/${baseName}` : baseName;

        if (mode === 'copy') {
          if (targetPath === item.path || fileEntries.some((e) => e.path === targetPath)) {
            const dot = baseName.lastIndexOf('.');
            const copyName = !item.is_dir && dot > 0
              ? `${baseName.slice(0, dot)}_copy${baseName.slice(dot)}`
              : `${baseName}_copy`;
            targetPath = currentDir ? `${currentDir}/${copyName}` : copyName;
          }
          await api(`/sites/${site.id}/files/copy`, {
            method: 'POST',
            body: JSON.stringify({ from: item.path, to: targetPath }),
          });
          processed++;
        } else {
          if (targetPath === item.path) continue;
          await api(`/sites/${site.id}/files/rename`, {
            method: 'POST',
            body: JSON.stringify({ from: item.path, to: targetPath }),
          });
          processed++;
        }
      }

      if (mode === 'cut') {
        if (processed === 0) {
          onNotify('Item(s) already in this folder');
          return;
        }
        fileClipboard = null;
      }

      await refreshFiles();
      onNotify(
        mode === 'copy'
          ? `Pasted ${processed} copied item(s)`
          : `Moved ${processed} item(s)`
      );
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  function openRenameModal(item: any) {
    contextMenu = null;
    renameModal = { item, newName: item.name };
  }

  async function submitRename(e?: Event) {
    e?.preventDefault();
    if (!renameModal || !renameModal.newName.trim()) return;
    const { item, newName } = renameModal;
    const trimmed = newName.trim();
    if (trimmed === item.name) {
      renameModal = null;
      return;
    }
    const parent = item.path.includes('/') ? item.path.slice(0, item.path.lastIndexOf('/')) : '';
    const to = parent ? `${parent}/${trimmed}` : trimmed;
    try {
      await api(`/sites/${site.id}/files/rename`, {
        method: 'POST',
        body: JSON.stringify({ from: item.path, to }),
      });
      renameModal = null;
      await refreshFiles();
      onNotify(`Renamed to "${trimmed}"`);
    } catch (err: any) {
      onNotify(err.message, true);
    }
  }

  function openChmodModal(item: any) {
    contextMenu = null;
    const raw = (item.permissions || (item.is_dir ? '0755' : '0644')).padStart(4, '0').slice(-4);
    chmodModal = { item, mode: raw, recursive: false };
  }

  function permOctalValue(): number {
    if (!chmodModal) return 0o755;
    const parsed = parseInt(chmodModal.mode || '0', 8);
    return Number.isNaN(parsed) ? 0 : parsed;
  }

  function hasPermBit(bit: number): boolean {
    return (permOctalValue() & bit) === bit;
  }

  function togglePermBit(bit: number) {
    if (!chmodModal) return;
    const next = permOctalValue() ^ bit;
    chmodModal.mode = next.toString(8).padStart(4, '0');
  }

  async function submitChmod(e?: Event) {
    e?.preventDefault();
    if (!chmodModal) return;
    try {
      await api(`/sites/${site.id}/files/chmod`, {
        method: 'POST',
        body: JSON.stringify({
          path: chmodModal.item.path,
          mode: chmodModal.mode,
          recursive: chmodModal.recursive,
        }),
      });
      const updatedName = chmodModal.item.name;
      const updatedMode = chmodModal.mode;
      chmodModal = null;
      await refreshFiles();
      onNotify(`Updated permissions for "${updatedName}" to ${updatedMode}`);
    } catch (err: any) {
      onNotify(err.message, true);
    }
  }

  function toggleSelectItem(path: string) {
    if (selectedPaths.includes(path)) {
      selectedPaths = selectedPaths.filter((p) => p !== path);
    } else {
      selectedPaths = [...selectedPaths, path];
    }
  }

  function toggleSelectAll() {
    const visiblePaths = filteredFileEntries.map((e) => e.path);
    if (allFilteredSelected) {
      const visibleSet = new Set(visiblePaths);
      selectedPaths = selectedPaths.filter((p) => !visibleSet.has(p));
    } else {
      selectedPaths = Array.from(new Set([...selectedPaths, ...visiblePaths]));
    }
  }

  function openDeleteModal(item: any) {
    contextMenu = null;
    deleteModal = { item };
  }

  function openBulkDeleteModal() {
    contextMenu = null;
    const items = fileEntries.filter((e) => selectedPaths.includes(e.path));
    if (items.length === 0) return;
    deleteModal = items.length === 1 ? { item: items[0] } : { items };
  }

  async function confirmDelete() {
    if (!deleteModal) return;
    const targets = deleteModal.items ?? (deleteModal.item ? [deleteModal.item] : []);
    if (targets.length === 0) return;
    try {
      await Promise.all(
        targets.map((target) =>
          api(`/sites/${site.id}/files?path=${encodeURIComponent(target.path)}`, { method: 'DELETE' })
        )
      );
      const deletedSet = new Set(targets.map((t) => t.path));
      if (selectedFilePath && deletedSet.has(selectedFilePath)) selectedFilePath = null;
      selectedPaths = selectedPaths.filter((p) => !deletedSet.has(p));
      deleteModal = null;
      await refreshFiles();
      onNotify(targets.length === 1 ? `Deleted "${targets[0].name}"` : `Deleted ${targets.length} items`);
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function compressSelected() {
    if (selectedPaths.length === 0) return;
    contextMenu = null;
    const archiveName =
      selectedPaths.length === 1
        ? `${selectedPaths[0]}.zip`
        : currentDir
          ? `${currentDir}/archive-${Date.now()}.zip`
          : `archive-${Date.now()}.zip`;
    try {
      await api(`/sites/${site.id}/files/compress`, {
        method: 'POST',
        body: JSON.stringify({ paths: selectedPaths, dest: archiveName, format: 'zip' }),
      });
      await refreshFiles();
      onNotify(`Compressed ${selectedPaths.length} item(s) to ${archiveName.split('/').pop()}`);
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function compressItem(path: string) {
    contextMenu = null;
    try {
      await api(`/sites/${site.id}/files/compress`, {
        method: 'POST',
        body: JSON.stringify({ paths: [path], dest: `${path}.zip`, format: 'zip' }),
      });
      await refreshFiles();
      onNotify(`Compressed to ${path}.zip`);
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function extractItem(path: string) {
    contextMenu = null;
    try {
      await api(`/sites/${site.id}/files/extract`, {
        method: 'POST',
        body: JSON.stringify({ archive: path, dest: currentDir || '.' }),
      });
      await refreshFiles();
      onNotify(`Extracted ${path}`);
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  function handleFileKeydown(e: KeyboardEvent) {
    if (activeTab !== 'files' || editingFile || renameModal || chmodModal || deleteModal || showNewFileModal || showNewFolderModal) {
      if (e.key === 'Escape') contextMenu = null;
      return;
    }
    const tag = (e.target as HTMLElement)?.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;

    if (e.key === 'Escape') {
      contextMenu = null;
      return;
    }
    const selected = fileEntries.find((f) => f.path === selectedFilePath);
    if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) {
      e.preventDefault();
      contextMenu = { x: 16, y: 80, item: selected || null };
      void tick().then(() => document.querySelector<HTMLButtonElement>('[data-file-menu] button')?.focus());
      return;
    }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'c' && (selectedPaths.length > 0 || selected)) {
      e.preventDefault();
      if (selectedPaths.length > 0) copySelected();
      else if (selected) copyItem(selected);
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'x' && (selectedPaths.length > 0 || selected)) {
      e.preventDefault();
      if (selectedPaths.length > 0) cutSelected();
      else if (selected) cutItem(selected);
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'v' && fileClipboard) {
      e.preventDefault();
      pasteItem();
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'r' && selected) {
      e.preventDefault();
      openRenameModal(selected);
    } else if ((e.key === 'Delete' || e.key === 'Backspace') && (selectedPaths.length > 0 || selected)) {
      e.preventDefault();
      if (selectedPaths.length > 0) {
        openBulkDeleteModal();
      } else if (selected) {
        openDeleteModal(selected);
      }
    }
  }

  async function addCron() {
    try {
      await api(`/sites/${site.id}/crons`, {
        method: 'POST',
        body: JSON.stringify({ schedule: cronPreset, command: cronCommand, enabled: true }),
      });
      cronCommand = '';
      await loadTabData('crons');
      onNotify('Cron job added');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function removeCron(cronId: string) {
    try {
      await api(`/sites/${site.id}/crons/${cronId}`, { method: 'DELETE' });
      await loadTabData('crons');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function saveVarnish() {
    try {
      const payload = {
        ...varnishCfg,
        cache_lifetime: Number(varnishCfg.cache_lifetime),
        excluded_params: varnishExParamsText.split(',').map((s: string) => s.trim()).filter(Boolean),
        excludes: varnishExcludesText.split('\n').map((s: string) => s.trim()).filter(Boolean),
      };
      const updated = await api(`/sites/${site.id}/varnish`, {
        method: 'PUT',
        body: JSON.stringify(payload),
      });
      varnishCfg = updated;
      await refreshGeneratedVhost();
      onNotify('Varnish configuration saved');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function purgeVarnish() {
    try {
      const res = await api(`/sites/${site.id}/varnish/purge`, {
        method: 'POST',
        body: JSON.stringify({ target: purgeTarget }),
      });
      onNotify(res.message);
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }
</script>

<svelte:window onkeydown={handleFileKeydown} onclick={(e) => { if (!(e.target as Element)?.closest?.('[data-file-menu]')) contextMenu = null; }} />

<div class="space-y-6">
  <!-- Site Hero Banner -->
  <div class="rounded-2xl bg-gradient-to-br from-[#0B1F24] via-[#0F2D33] to-[#114247] p-6 text-white shadow-lg shadow-slate-900/10">
    <div class="flex flex-wrap items-start justify-between gap-4">
      <div class="space-y-2.5">
        <button
          type="button"
          onclick={onBack}
          class="inline-flex items-center gap-1.5 rounded-lg bg-white/10 px-3 py-1.5 text-sm font-medium text-teal-200 transition hover:bg-white/20 hover:text-white"
        >
          ← Back to Sites
        </button>
        <h1 class="text-2xl font-bold tracking-tight text-white lg:text-3xl">{site.domain}</h1>
        <div class="flex flex-wrap items-center gap-2 text-xs font-mono text-teal-100">
          <span class="rounded-lg bg-white/10 px-2.5 py-1 ring-1 ring-white/15">{site.site_type}</span>
          <span class="rounded-lg bg-white/10 px-2.5 py-1 ring-1 ring-white/15">{site.vhost_template}</span>
          <span class="rounded-lg bg-white/10 px-2.5 py-1 ring-1 ring-white/15">user: {site.site_user}</span>
          <span class="rounded-lg bg-white/10 px-2.5 py-1 ring-1 ring-white/15">{site.root_dir}</span>
        </div>
      </div>
    </div>
  </div>

  <!-- 10 Tabs Pill Bar -->
  <div class="flex flex-wrap gap-1.5 rounded-2xl border border-slate-200/80 bg-white p-1.5 shadow-xs dark:border-slate-800 dark:bg-[#11191D]" role="tablist">
    {#each tabs as t}
      <button
        type="button"
        role="tab"
        aria-selected={activeTab === t.id}
        onclick={() => selectTab(t.id)}
        class="rounded-xl px-3.5 py-2 text-sm font-semibold transition {activeTab === t.id
          ? 'bg-teal-700 text-white shadow-xs'
          : 'text-slate-600 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800'}"
      >
        {t.label}
      </button>
    {/each}
  </div>

  <!-- Tab 1: Vhost -->
  {#if activeTab === 'vhost'}
    <div class="space-y-3 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
      <div class="flex items-center justify-between">
        <h2 class="text-base font-semibold">NGINX Virtual Host Configuration</h2>
        <label class="flex items-center gap-2 text-sm">
          <input type="checkbox" bind:checked={http3Enabled} /> Enable HTTP/3 (QUIC)
        </label>
      </div>
      <textarea
        bind:value={vhostContent}
        rows="18"
        class="w-full rounded-md border border-slate-300 bg-slate-950 p-3 font-mono text-sm text-emerald-300 focus:outline-none focus:ring-2 focus:ring-sky-500 dark:border-slate-700"
      ></textarea>
      <button
        type="button"
        disabled={busy}
        onclick={() => saveVhost()}
        class="rounded-xl bg-teal-700 px-4 py-2 text-sm font-medium text-white hover:bg-teal-800 disabled:opacity-50"
      >
        {busy ? 'Validating & Reloading...' : 'Save & Reload NGINX'}
      </button>
      <button type="button" disabled={busy} onclick={() => saveVhost(true)}
        class="ml-2 rounded-xl border border-slate-300 px-4 py-2 text-sm disabled:opacity-50">
        Reset to default template
      </button>
    </div>

  <!-- Tab 2: Settings -->
  {:else if activeTab === 'settings'}
    <div class="space-y-4 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
      <h2 class="text-base font-semibold">Domain & Runtime Settings</h2>
      <div class="grid gap-4 md:grid-cols-2">
        <div>
          <label for="aliases" class="block text-xs font-medium text-slate-600 dark:text-slate-300">Domain Aliases (comma separated)</label>
          <input id="aliases" type="text" bind:value={aliasesText} class="mt-1 w-full rounded-md border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
        </div>
        <div class="flex items-end gap-4">
          <label class="flex items-center gap-2 text-sm">
            <input type="checkbox" bind:checked={http3Enabled} /> Enable HTTP/3
          </label>
        </div>
      </div>

      {#if site.site_type === 'php' || site.site_type === 'wordpress'}
        <div class="grid gap-4 border-t border-slate-200 pt-4 dark:border-slate-800 md:grid-cols-3">
          <div>
            <label for="phpver" class="block text-xs font-medium">PHP Version</label>
            <select id="phpver" bind:value={phpSettings.version} class="mt-1 w-full rounded-md border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800">
              {#each ['8.2', '8.3', '8.4', '8.5', '8.6'] as v}
                <option value={v}>PHP {v}</option>
              {/each}
            </select>
          </div>
          <div>
            <label for="memlim" class="block text-xs font-medium">memory_limit</label>
            <input id="memlim" type="text" bind:value={phpSettings.memory_limit} class="mt-1 w-full rounded-md border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          </div>
          <div>
            <label for="exectime" class="block text-xs font-medium">max_execution_time</label>
            <input id="exectime" type="number" bind:value={phpSettings.max_execution_time} class="mt-1 w-full rounded-md border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          </div>
          <div>
            <label for="inputvars" class="block text-xs font-medium">max_input_vars</label>
            <input id="inputvars" type="number" bind:value={phpSettings.max_input_vars} class="mt-1 w-full rounded-md border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          </div>
          <div>
            <label for="postmax" class="block text-xs font-medium">post_max_size</label>
            <input id="postmax" type="text" bind:value={phpSettings.post_max_size} class="mt-1 w-full rounded-md border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          </div>
          <div>
            <label for="upmax" class="block text-xs font-medium">upload_max_filesize</label>
            <input id="upmax" type="text" bind:value={phpSettings.upload_max_filesize} class="mt-1 w-full rounded-md border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          </div>
        </div>
        <div class="grid gap-4 md:grid-cols-2">
          <div>
            <label for="addini" class="block text-xs font-medium">Additional php.ini Configuration</label>
            <textarea id="addini" rows="3" bind:value={phpSettings.additional_ini} class="mt-1 w-full rounded-md border border-slate-300 p-2 font-mono text-xs dark:border-slate-700 dark:bg-slate-800"></textarea>
          </div>
          <div>
            <label for="fpmset" class="block text-xs font-medium">PHP-FPM Settings</label>
            <textarea id="fpmset" rows="3" bind:value={phpSettings.fpm_settings} class="mt-1 w-full rounded-md border border-slate-300 p-2 font-mono text-xs dark:border-slate-700 dark:bg-slate-800"></textarea>
          </div>
        </div>
      {:else if site.site_type !== 'static_html'}
        <div class="grid gap-4 border-t border-slate-200 pt-4 dark:border-slate-800 md:grid-cols-3">
          <div>
            <label for="appport" class="block text-xs font-medium">App Port</label>
            <input id="appport" type="number" bind:value={appPort} class="mt-1 w-full rounded-md border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          </div>
          <div>
            <label for="proxyurl" class="block text-xs font-medium">Reverse Proxy URL</label>
            <input id="proxyurl" type="text" bind:value={proxyUrl} placeholder="http://127.0.0.1:3000" class="mt-1 w-full rounded-md border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          </div>
          <div>
            <label for="rtver" class="block text-xs font-medium">Runtime Version</label>
            {#if site.site_type === 'nodejs'}
              <select id="rtver" bind:value={runtimeVersion} class="mt-1 w-full rounded-md border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800">
                <option value="24">Node.js 24 (Latest)</option>
                <option value="22">Node.js 22 (LTS)</option>
                <option value="20">Node.js 20 (LTS)</option>
              </select>
            {:else if site.site_type === 'python'}
              <select id="rtver" bind:value={runtimeVersion} class="mt-1 w-full rounded-md border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800">
                <option value="3.14">Python 3.14 (Latest)</option>
                <option value="3.13">Python 3.13</option>
                <option value="3.12">Python 3.12</option>
              </select>
            {:else}
              <input id="rtver" type="text" bind:value={runtimeVersion} class="mt-1 w-full rounded-md border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
            {/if}
          </div>
        </div>
      {/if}

      <button type="button" onclick={saveSettings} class="rounded-xl bg-teal-700 px-4 py-2 text-sm font-medium text-white hover:bg-teal-800">
        Save Settings
      </button>
    </div>

  <!-- Tab 3: Databases -->
  {:else if activeTab === 'databases'}
    <div class="space-y-6">
      <!-- Card 1: Databases -->
      <div class="overflow-hidden rounded-2xl border border-slate-200/80 bg-white shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <div class="flex flex-wrap items-center justify-between gap-4 border-b border-slate-200/80 px-6 py-4 dark:border-slate-800">
          <div>
            <h2 class="text-lg font-semibold text-slate-900 dark:text-white">Databases</h2>
            <p class="mt-0.5 font-mono text-xs text-slate-500 dark:text-slate-400">
              Host: <span class="font-semibold text-slate-700 dark:text-slate-200">127.0.0.1</span>
              <span class="mx-2">·</span>
              Port: <span class="font-semibold text-slate-700 dark:text-slate-200">3306</span>
            </p>
          </div>
          <button
            type="button"
            onclick={() => (showAddDbModal = true)}
            class="rounded-xl bg-teal-700 px-4 py-2 text-sm font-semibold text-white transition hover:bg-teal-800"
          >
            + Add Database
          </button>
        </div>

        {#if databases.length === 0}
          <div class="p-8 text-center text-sm text-slate-500 dark:text-slate-400">
            No databases attached to this site yet. Click <strong class="text-teal-700 dark:text-teal-400">+ Add Database</strong> to create one.
          </div>
        {:else}
          <div class="overflow-x-auto">
            <table class="w-full text-left text-[15px]">
              <thead>
                <tr class="border-b border-slate-200/80 text-xs font-semibold uppercase tracking-wider text-slate-500 dark:border-slate-800">
                  <th class="px-6 py-3.5">Database</th>
                  {#if isAdmin}<th class="px-6 py-3.5">Server</th>{/if}
                  <th class="px-6 py-3.5">Charset</th>
                  <th class="px-6 py-3.5 text-right">Action</th>
                </tr>
              </thead>
              <tbody>
                {#each databases as db}
                  <tr class="border-b border-slate-100 last:border-b-0 hover:bg-slate-50/70 dark:border-slate-800/60 dark:hover:bg-slate-800/30">
                    <td class="px-6 py-4 font-semibold text-slate-900 dark:text-white">{db.name}</td>
                    {#if isAdmin}
                      <td class="px-6 py-4 text-sm">{dbServers.find(s => s.id === db.db_server_id)?.name ?? 'Unknown'}</td>
                    {/if}
                    <td class="px-6 py-4 font-mono text-xs text-slate-500 dark:text-slate-400">{db.charset}</td>
                    <td class="px-6 py-4 text-right space-x-4">
                      <button type="button" onclick={() => openImportDbModal({ id: db.id, name: db.name })} class="text-sm font-medium text-emerald-700 hover:underline dark:text-emerald-400">Import SQL</button>
                      <button type="button" onclick={() => exportDb(db.id)} class="text-sm font-medium text-teal-700 hover:underline dark:text-teal-400">Export SQL</button>
                      <button type="button" onclick={() => removeDb(db.id)} class="text-sm font-medium text-rose-600 hover:underline">Delete</button>
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}
      </div>

      <!-- Card 2: Database Users -->
      <div class="overflow-hidden rounded-2xl border border-slate-200/80 bg-white shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <div class="flex flex-wrap items-center justify-between gap-4 border-b border-slate-200/80 px-6 py-4 dark:border-slate-800">
          <h2 class="text-lg font-semibold text-slate-900 dark:text-white">Database Users</h2>
          <button
            type="button"
            disabled={databases.length === 0}
            onclick={() => {
              addDbUserTarget = databases[0]?.id || '';
              showAddDbUserModal = true;
            }}
            class="rounded-xl bg-teal-700 px-4 py-2 text-sm font-semibold text-white transition hover:bg-teal-800 disabled:opacity-50"
          >
            + Add Database User
          </button>
        </div>

        {#if dbUserRows.length === 0}
          <div class="p-8 text-center text-sm text-slate-500 dark:text-slate-400">
            No database users found.
          </div>
        {:else}
          <div class="overflow-x-auto">
            <table class="w-full text-left text-[15px]">
              <thead>
                <tr class="border-b border-slate-200/80 text-xs font-semibold uppercase tracking-wider text-slate-500 dark:border-slate-800">
                  <th class="px-6 py-3.5">User Name</th>
                  <th class="px-6 py-3.5">Database</th>
                  <th class="px-6 py-3.5">phpMyAdmin</th>
                  <th class="px-6 py-3.5">Permissions</th>
                  <th class="px-6 py-3.5 text-right">Action</th>
                </tr>
              </thead>
              <tbody>
                {#each dbUserRows as u}
                  <tr class="border-b border-slate-100 last:border-b-0 hover:bg-slate-50/70 dark:border-slate-800/60 dark:hover:bg-slate-800/30">
                    <td class="px-6 py-4 font-semibold text-slate-900 dark:text-white">{u.username}</td>
                    <td class="px-6 py-4 text-slate-600 dark:text-slate-300">{u.dbName}</td>
                    <td class="px-6 py-4">
                      <button type="button" onclick={() => openPhpMyAdmin(u.dbId, u.privilege === 'read_only')} class="text-sm font-semibold text-teal-700 hover:underline dark:text-teal-400">Manage</button>
                    </td>
                    <td class="px-6 py-4">
                      <span class="rounded-lg bg-slate-100 px-2.5 py-1 text-xs font-medium text-slate-700 dark:bg-slate-800 dark:text-slate-300">
                        {u.privilege === 'read_only' ? 'Read Only' : 'Read and Write'}
                      </span>
                    </td>
                    <td class="px-6 py-4 text-right">
                      <button type="button" onclick={() => removeDbUser(u.dbId, u.id)} class="text-sm font-medium text-rose-600 hover:underline">Delete</button>
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}
      </div>
    </div>

    <!-- Add Database Modal -->
    {#if showAddDbModal}
      <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-xs" role="dialog" aria-modal="true">
        <div class="w-full max-w-md overflow-hidden rounded-2xl border border-slate-200/80 bg-white shadow-2xl dark:border-slate-800 dark:bg-[#11191D]">
          <div class="flex items-center justify-between bg-gradient-to-r from-[#0B1F24] via-[#0F2D33] to-[#114247] px-6 py-4 text-white">
            <h3 class="text-lg font-bold">Add Database</h3>
            <button type="button" onclick={() => (showAddDbModal = false)} class="rounded-lg bg-white/10 px-3 py-1 text-sm text-teal-100 hover:bg-white/20">Close</button>
          </div>
          <form onsubmit={createDb} class="space-y-4 p-6">
            <div>
              <label for="newdbname" class="block text-sm font-medium text-slate-700 dark:text-slate-300">Database Name</label>
              <input id="newdbname" type="text" required bind:value={newDbName} placeholder="my_database" class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900" />
              {#if isAdmin && dbServers.some(s => !s.is_local)}
                <label for="db-server" class="mt-4 block text-sm font-medium">Database server</label>
                <select id="db-server" bind:value={dbServerId} class="mt-1.5 w-full rounded-xl border border-slate-300 px-3 py-2 dark:bg-slate-900">
                  <option value="">Local MariaDB</option>
                  {#each dbServers.filter(s => !s.is_local) as server}
                    <option value={server.id}>{server.name}</option>
                  {/each}
                </select>
                {#if dbServerId}<p class="mt-2 text-xs text-slate-500">phpMyAdmin is available for local databases only.</p>{/if}
              {/if}
            </div>
            <div>
              <label for="newdbuser" class="block text-sm font-medium text-slate-700 dark:text-slate-300">Database User Name</label>
              <input id="newdbuser" type="text" required bind:value={newDbUser} placeholder="my_db_user" class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900" />
            </div>
            <div>
              <label for="newdbpass" class="block text-sm font-medium text-slate-700 dark:text-slate-300">Database User Password</label>
              <PasswordInput id="newdbpass" required bind:value={newDbPass} ariaLabel="Database Password" class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900" />
            </div>
            <div class="flex justify-end gap-2.5 pt-2">
              <button type="button" onclick={() => (showAddDbModal = false)} class="rounded-xl border border-slate-200 px-4 py-2 text-sm font-medium dark:border-slate-700">Cancel</button>
              <button type="submit" class="rounded-xl bg-teal-700 px-4 py-2 text-sm font-semibold text-white hover:bg-teal-800">Add Database</button>
            </div>
          </form>
        </div>
      </div>
    {/if}

    <!-- Add Database User Modal -->
    {#if showAddDbUserModal}
      <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-xs" role="dialog" aria-modal="true">
        <div class="w-full max-w-md overflow-hidden rounded-2xl border border-slate-200/80 bg-white shadow-2xl dark:border-slate-800 dark:bg-[#11191D]">
          <div class="flex items-center justify-between bg-gradient-to-r from-[#0B1F24] via-[#0F2D33] to-[#114247] px-6 py-4 text-white">
            <h3 class="text-lg font-bold">Add Database User</h3>
            <button type="button" onclick={() => (showAddDbUserModal = false)} class="rounded-lg bg-white/10 px-3 py-1 text-sm text-teal-100 hover:bg-white/20">Close</button>
          </div>
          <form onsubmit={addDbUser} class="space-y-4 p-6">
            <div>
              <label for="seldb" class="block text-sm font-medium text-slate-700 dark:text-slate-300">Database</label>
              <select id="seldb" required bind:value={addDbUserTarget} class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900">
                {#each databases as db}
                  <option value={db.id}>{db.name}</option>
                {/each}
              </select>
            </div>
            <div>
              <label for="extradbu" class="block text-sm font-medium text-slate-700 dark:text-slate-300">User Name</label>
              <input id="extradbu" type="text" required bind:value={extraDbUsername} placeholder="db_user" class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900" />
            </div>
            <div>
              <label for="extradbp" class="block text-sm font-medium text-slate-700 dark:text-slate-300">Password</label>
              <PasswordInput id="extradbp" required bind:value={extraDbPassword} ariaLabel="Database User Password" class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900" />
            </div>
            <div>
              <label for="extradbpriv" class="block text-sm font-medium text-slate-700 dark:text-slate-300">Permissions</label>
              <select id="extradbpriv" bind:value={extraDbPriv} class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900">
                <option value="read_write">Read and Write</option>
                <option value="read_only">Read Only</option>
              </select>
            </div>
            <div class="flex justify-end gap-2.5 pt-2">
              <button type="button" onclick={() => (showAddDbUserModal = false)} class="rounded-xl border border-slate-200 px-4 py-2 text-sm font-medium dark:border-slate-700">Cancel</button>
              <button type="submit" class="rounded-xl bg-teal-700 px-4 py-2 text-sm font-semibold text-white hover:bg-teal-800">Add Database User</button>
            </div>
          </form>
        </div>
      </div>
    {/if}

    <!-- Import SQL Modal -->
    {#if importDbModal}
      <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-xs" role="dialog" aria-modal="true">
        <div class="w-full max-w-lg overflow-hidden rounded-2xl border border-slate-200/80 bg-white shadow-2xl dark:border-slate-800 dark:bg-[#11191D]">
          <div class="flex items-center justify-between bg-gradient-to-r from-[#0B1F24] via-[#0F2D33] to-[#114247] px-6 py-4 text-white">
            <h3 class="text-lg font-bold">Import SQL into <span class="font-mono text-teal-300">{importDbModal.name}</span></h3>
            <button
              type="button"
              disabled={importingDb}
              onclick={() => (importDbModal = null)}
              class="rounded-lg bg-white/10 px-3 py-1 text-sm text-teal-100 hover:bg-white/20 disabled:opacity-40"
            >
              Close
            </button>
          </div>
          <form onsubmit={runImportDb} class="space-y-4 p-6">
            <div class="flex gap-2 rounded-xl bg-slate-100 p-1 dark:bg-slate-800">
              <button
                type="button"
                disabled={importingDb}
                onclick={() => (importDbMode = 'upload')}
                class="flex-1 rounded-lg px-3 py-1.5 text-xs font-semibold transition {importDbMode === 'upload' ? 'bg-white text-teal-800 shadow-xs dark:bg-slate-900 dark:text-teal-300' : 'text-slate-600 dark:text-slate-300'}"
              >
                Upload from Computer
              </button>
              <button
                type="button"
                disabled={importingDb}
                onclick={() => (importDbMode = 'existing')}
                class="flex-1 rounded-lg px-3 py-1.5 text-xs font-semibold transition {importDbMode === 'existing' ? 'bg-white text-teal-800 shadow-xs dark:bg-slate-900 dark:text-teal-300' : 'text-slate-600 dark:text-slate-300'}"
              >
                Select File in Site Root
              </button>
            </div>

            {#if importDbMode === 'upload'}
              <div>
                <label for="sqluploadfile" class="block text-sm font-medium text-slate-700 dark:text-slate-300">
                  SQL / Gzip / Zip File (.sql, .sql.gz, .zip)
                </label>
                <input
                  id="sqluploadfile"
                  type="file"
                  accept=".sql,.gz,.zip"
                  disabled={importingDb}
                  onchange={(ev) => {
                    const inp = ev.target as HTMLInputElement;
                    importDbFile = inp.files?.[0] || null;
                  }}
                  class="mt-1.5 block w-full rounded-xl border border-slate-200 px-3 py-2 text-sm file:mr-3 file:rounded-lg file:border-0 file:bg-teal-700 file:px-3 file:py-1.5 file:text-xs file:font-semibold file:text-white dark:border-slate-700 dark:bg-slate-900"
                />
                <p class="mt-1.5 text-xs text-slate-500 dark:text-slate-400">
                  Supports large WordPress dumps (GB-scale, MySQL 8 collations auto-normalized for MariaDB) via chunked streaming.
                </p>
              </div>
            {:else}
              <div>
                <label for="sqlexistingpath" class="block text-sm font-medium text-slate-700 dark:text-slate-300">
                  Relative Path in <span class="font-mono text-xs">/htdocs</span>
                </label>
                <input
                  id="sqlexistingpath"
                  type="text"
                  disabled={importingDb}
                  bind:value={importDbExistingPath}
                  placeholder="import_lppm.sql"
                  class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 font-mono text-sm dark:border-slate-700 dark:bg-slate-900"
                />
                {#if importDbFilesList.length > 0}
                  <div class="mt-2 flex flex-wrap gap-1.5">
                    {#each importDbFilesList as f}
                      <button
                        type="button"
                        disabled={importingDb}
                        onclick={() => (importDbExistingPath = f.path)}
                        class="rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1 font-mono text-xs text-slate-700 hover:border-teal-500 hover:text-teal-700 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200"
                      >
                        {f.name} ({formatBytes(f.size)})
                      </button>
                    {/each}
                  </div>
                {/if}
              </div>
            {/if}

            {#if importingDb}
              <div class="rounded-xl border border-teal-200/80 bg-teal-50/70 p-3.5 dark:border-teal-800/60 dark:bg-teal-950/30">
                <div class="mb-1.5 flex items-center justify-between gap-2 text-xs font-medium text-teal-800 dark:text-teal-300">
                  <span class="truncate">{importDbPhase || 'Importing...'}</span>
                  <span class="shrink-0 font-mono font-semibold tabular-nums">{importDbProgress}%</span>
                </div>
                <div class="h-2 w-full overflow-hidden rounded-full bg-teal-100 dark:bg-slate-800">
                  <div class="h-full rounded-full bg-teal-600 transition-all duration-200" style={`width: ${importDbProgress}%`}></div>
                </div>
              </div>
            {/if}

            <div class="flex justify-end gap-2.5 pt-2">
              {#if importingDb && importDbAbortCtrl}
                <button type="button" onclick={cancelImportDb} class="rounded-xl border border-rose-300 px-4 py-2 text-sm font-semibold text-rose-600 hover:bg-rose-50 dark:border-rose-800 dark:text-rose-400">
                  Cancel Upload
                </button>
              {:else}
                <button type="button" disabled={importingDb} onclick={() => (importDbModal = null)} class="rounded-xl border border-slate-200 px-4 py-2 text-sm font-medium disabled:opacity-40 dark:border-slate-700">
                  Cancel
                </button>
              {/if}
              <button type="submit" disabled={importingDb} class="rounded-xl bg-teal-700 px-4 py-2 text-sm font-semibold text-white hover:bg-teal-800 disabled:opacity-50">
                {importingDb ? 'Importing...' : 'Start Import'}
              </button>
            </div>
          </form>
        </div>
      </div>
    {/if}

  <!-- Tab 4: SSL/TLS -->
  {:else if activeTab === 'ssl'}
    <div class="space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <div>
          <h2 class="text-base font-semibold">SSL/TLS Certificates</h2>
          <p class="text-xs text-slate-500">Issue free Let's Encrypt certificates or import custom PEM certificates.</p>
        </div>
        <button type="button" disabled={busy} onclick={issueLetsEncrypt} class="rounded-md bg-emerald-600 px-4 py-2 text-sm font-medium text-white hover:bg-emerald-700 disabled:opacity-50">
          {busy ? 'Issuing...' : "New Let's Encrypt Certificate"}
        </button>
      </div>

      {#each certs as c}
        <div class="rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs text-sm dark:border-slate-800 dark:bg-[#11191D]">
          <div class="font-semibold">{c.issuer}</div>
          <div class="mt-1 text-xs text-slate-500">Valid: {c.valid_from} to {c.valid_until} | SANs: {(c.sans || []).join(', ')}</div>
        </div>
      {/each}

      <div class="space-y-3 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <h3 class="text-sm font-semibold">Import Custom Certificate</h3>
        <textarea rows="3" placeholder="-----BEGIN CERTIFICATE-----" bind:value={importCert} class="w-full rounded-xl border border-slate-200 p-2 font-mono text-xs dark:border-slate-700 dark:bg-slate-800"></textarea>
        <textarea rows="3" placeholder="-----BEGIN PRIVATE KEY-----" bind:value={importKey} class="w-full rounded-xl border border-slate-200 p-2 font-mono text-xs dark:border-slate-700 dark:bg-slate-800"></textarea>
        <textarea rows="2" placeholder="Certificate Chain (optional)" bind:value={importChain} class="w-full rounded-xl border border-slate-200 p-2 font-mono text-xs dark:border-slate-700 dark:bg-slate-800"></textarea>
        <button type="button" onclick={importCustomSsl} class="rounded-xl bg-teal-700 px-4 py-2 text-sm font-medium text-white hover:bg-teal-800">Import Certificate</button>
      </div>
    </div>

  <!-- Tab 5: Security -->
  {:else if activeTab === 'security'}
    <div class="space-y-4 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
      <h2 class="text-base font-semibold">Site Security Controls</h2>
      <label class="flex items-center gap-2 text-sm font-medium">
        <input type="checkbox" bind:checked={secBasicEnabled} /> Enable NGINX Basic Authentication
      </label>
      <div class="grid gap-3 md:grid-cols-2">
        <input type="text" placeholder="Basic Auth Username" bind:value={secBasicUser} class="rounded-md border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
        <PasswordInput bind:value={secBasicPass} ariaLabel="Basic Auth Password" class="w-full rounded-md border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
      </div>
      <div class="grid gap-4 md:grid-cols-2">
        <div>
          <label for="ipblk" class="block text-xs font-medium">IP Blocker (1 IP or CIDR per line)</label>
          <textarea id="ipblk" rows="4" bind:value={ipBlockText} placeholder="192.168.1.10" class="mt-1 w-full rounded-xl border border-slate-200 p-2 font-mono text-xs dark:border-slate-700 dark:bg-slate-800"></textarea>
        </div>
        <div>
          <label for="botblk" class="block text-xs font-medium">Bot Blocker (User-Agent per line)</label>
          <textarea id="botblk" rows="4" bind:value={botBlockText} placeholder="BadBot" class="mt-1 w-full rounded-xl border border-slate-200 p-2 font-mono text-xs dark:border-slate-700 dark:bg-slate-800"></textarea>
        </div>
      </div>
      <button type="button" onclick={saveSecurity} class="rounded-xl bg-teal-700 px-4 py-2 text-sm font-medium text-white hover:bg-teal-800">Save Security Settings</button>
    </div>

  <!-- Tab 6: SSH / FTP -->
  {:else if activeTab === 'ssh'}
    <div class="grid gap-4 md:grid-cols-2">
      <div class="space-y-3 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <h2 class="text-base font-semibold">SSH Users</h2>
        <div class="flex gap-2">
          <input type="text" placeholder="Username" bind:value={newSshUser} class="w-full rounded-xl border border-slate-200 px-2.5 py-1.5 text-sm dark:border-slate-700 dark:bg-slate-800" />
          <PasswordInput bind:value={newSshPass} ariaLabel="SSH User Password" class="w-full rounded-xl border border-slate-200 px-2.5 py-1.5 text-sm dark:border-slate-700 dark:bg-slate-800" />
          <button type="button" onclick={addSshUser} class="rounded-xl bg-teal-700 px-3 py-1.5 text-sm text-white">Add</button>
        </div>
        {#each sshUsers as u}
          <div class="rounded border border-slate-200 p-2.5 text-xs dark:border-slate-800">
            <div class="flex items-center justify-between">
              <span class="font-semibold">{u.username}</span>
              <div class="flex items-center gap-3">
                <button type="button" onclick={() => (keyTargetSshId = keyTargetSshId === u.id ? '' : u.id)} class="text-teal-700 hover:underline">+ SSH Key ({u.public_keys?.length || 0})</button>
                {#if u.username !== site.site_user}
                  <button type="button" onclick={async () => { await api(`/sites/${site.id}/ssh/${u.id}`, { method: 'DELETE' }); await loadTabData('ssh'); onNotify('SSH user deleted'); }} class="text-rose-600 hover:underline">Delete</button>
                {/if}
              </div>
            </div>
            <div class="text-slate-500">{u.home_dir}</div>
            {#if keyTargetSshId === u.id}
              <div class="mt-2 flex gap-2">
                <input type="text" placeholder="ssh-ed25519 AAAA..." bind:value={newSshKey} class="w-full rounded-xl border border-slate-200 px-2 py-1 text-xs dark:border-slate-700 dark:bg-slate-800" />
                <button type="button" onclick={() => addSshKey(u.id)} class="rounded-xl bg-teal-700 px-2 py-1 text-white">Save</button>
              </div>
            {/if}
          </div>
        {/each}
      </div>

      <div class="space-y-3 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <h2 class="text-base font-semibold">FTP Users</h2>
        <div class="grid grid-cols-3 gap-2">
          <input type="text" placeholder="Username" bind:value={newFtpUser} class="rounded-xl border border-slate-200 px-2.5 py-1.5 text-sm dark:border-slate-700 dark:bg-slate-800" />
          <PasswordInput bind:value={newFtpPass} ariaLabel="FTP User Password" class="w-full rounded-xl border border-slate-200 px-2.5 py-1.5 text-sm dark:border-slate-700 dark:bg-slate-800" />
          <input type="text" placeholder="/subdir" bind:value={newFtpDir} class="rounded-xl border border-slate-200 px-2.5 py-1.5 text-sm dark:border-slate-700 dark:bg-slate-800" />
        </div>
        <button type="button" onclick={addFtpUser} class="rounded-xl bg-teal-700 px-3 py-1.5 text-sm text-white">Add FTP User</button>
        {#each ftpUsers as f}
          <div class="flex items-center justify-between rounded border border-slate-200 p-2.5 text-xs dark:border-slate-800">
            <span><strong>{f.username}</strong> ({f.directory})</span>
            <button type="button" onclick={async () => { await api(`/sites/${site.id}/ftp/${f.id}`, { method: 'DELETE' }); await loadTabData('ssh'); onNotify('FTP user deleted'); }} class="text-rose-600 hover:underline">Delete</button>
          </div>
        {/each}
      </div>
    </div>

  <!-- Tab 7: File Manager -->
  {:else if activeTab === 'files'}
    {#snippet treeBranch(dirPath: string, depth: number)}
      {@const children = treeDirs[dirPath] || []}
      {#each children as dir}
        <div>
          <div
            class={`group flex items-center gap-1.5 rounded-lg px-2 py-1.5 text-sm transition ${
              currentDir === dir.path
                ? 'bg-teal-50 font-semibold text-teal-800 dark:bg-teal-950/60 dark:text-teal-300'
                : 'text-slate-700 hover:bg-slate-100/80 dark:text-slate-300 dark:hover:bg-slate-800/60'
            }`}
            style={`padding-left: ${depth * 14 + 8}px`}
          >
            <button
              type="button"
              onclick={() => toggleTreeDir(dir.path)}
              aria-label={`Toggle ${dir.name}`}
              class="flex h-5 w-5 shrink-0 items-center justify-center rounded text-slate-400 hover:bg-slate-200/70 hover:text-slate-700 dark:hover:bg-slate-700"
            >
              <svg class={`h-3.5 w-3.5 transition-transform ${expandedDirs[dir.path] ? 'rotate-90' : ''}`} viewBox="0 0 20 20" fill="currentColor">
                <path fill-rule="evenodd" d="M7.21 14.77a.75.75 0 01.02-1.06L11.168 10 7.23 6.29a.75.75 0 111.04-1.08l4.5 4.25a.75.75 0 010 1.08l-4.5 4.25a.75.75 0 01-1.06-.02z" clip-rule="evenodd" />
              </svg>
            </button>
            <button
              type="button"
              onclick={() => openDir(dir.path)}
              class="flex min-w-0 flex-1 items-center gap-2 text-left"
            >
              <svg class={`h-4 w-4 shrink-0 ${currentDir === dir.path ? 'text-teal-600 dark:text-teal-400' : 'text-amber-500/90'}`} viewBox="0 0 24 24" fill="currentColor">
                <path d="M10 4H4c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2h-8l-2-2z" />
              </svg>
              <span class="truncate">{dir.name}</span>
            </button>
          </div>
          {#if expandedDirs[dir.path]}
            {@render treeBranch(dir.path, depth + 1)}
          {/if}
        </div>
      {/each}
    {/snippet}

    <div class="overflow-hidden rounded-2xl border border-slate-200/80 bg-white shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
      <div class="flex flex-col lg:flex-row">
        <!-- Left Sidebar: Add New + Directory Tree -->
        <aside class="w-full shrink-0 border-b border-slate-200/80 bg-slate-50/60 p-4 lg:w-64 lg:border-b-0 lg:border-r dark:border-slate-800 dark:bg-[#0D1418]">
          <div class="relative mb-4">
            <input bind:this={fileUploadInput} type="file" multiple class="hidden" onchange={uploadFiles} />
            <button
              type="button"
              disabled={uploadingFiles}
              onclick={(e) => { e.stopPropagation(); showAddMenu = !showAddMenu; }}
              class="flex w-full items-center justify-center gap-2 rounded-xl bg-teal-700 px-4 py-2.5 text-sm font-semibold text-white shadow-xs transition hover:bg-teal-800 disabled:opacity-50"
            >
              <svg class="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2">
                <path stroke-linecap="round" stroke-linejoin="round" d="M12 5v14M5 12h14" />
              </svg>
              <span>{uploadingFiles ? `Uploading ${uploadProgress ?? 0}%` : 'Add New'}</span>
            </button>

            {#if showAddMenu}
              <div class="absolute left-0 right-0 z-30 mt-2 overflow-hidden rounded-xl border border-slate-200/90 bg-white py-1.5 shadow-xl dark:border-slate-700 dark:bg-[#11191D]">
                <button
                  type="button"
                  onclick={() => { showAddMenu = false; showNewFileModal = true; }}
                  class="flex w-full items-center gap-3 px-4 py-2.5 text-left text-sm font-medium text-slate-700 transition hover:bg-teal-50 hover:text-teal-800 dark:text-slate-200 dark:hover:bg-slate-800"
                >
                  <svg class="h-4 w-4 text-teal-600" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                    <path stroke-linecap="round" stroke-linejoin="round" d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
                    <path stroke-linecap="round" stroke-linejoin="round" d="M14 2v6h6M12 18v-6M9 15h6" />
                  </svg>
                  <span>Add new file</span>
                </button>
                <button
                  type="button"
                  onclick={() => { showAddMenu = false; showNewFolderModal = true; }}
                  class="flex w-full items-center gap-3 px-4 py-2.5 text-left text-sm font-medium text-slate-700 transition hover:bg-teal-50 hover:text-teal-800 dark:text-slate-200 dark:hover:bg-slate-800"
                >
                  <svg class="h-4 w-4 text-amber-500" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                    <path stroke-linecap="round" stroke-linejoin="round" d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
                    <path stroke-linecap="round" stroke-linejoin="round" d="M12 11v6M9 14h6" />
                  </svg>
                  <span>Add new folder</span>
                </button>
                <button
                  type="button"
                  onclick={() => { showAddMenu = false; fileUploadInput?.click(); }}
                  class="flex w-full items-center gap-3 px-4 py-2.5 text-left text-sm font-medium text-slate-700 transition hover:bg-teal-50 hover:text-teal-800 dark:text-slate-200 dark:hover:bg-slate-800"
                >
                  <svg class="h-4 w-4 text-sky-600" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                    <path stroke-linecap="round" stroke-linejoin="round" d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M17 8l-5-5-5 5M12 3v12" />
                  </svg>
                  <span>Upload file</span>
                </button>
              </div>
            {/if}
          </div>

          <!-- Folder Tree -->
          <div class="max-h-[520px] space-y-0.5 overflow-y-auto pr-1">
            <div
              class={`flex items-center gap-1.5 rounded-lg px-2 py-1.5 text-sm transition ${
                currentDir === ''
                  ? 'bg-teal-50 font-semibold text-teal-800 dark:bg-teal-950/60 dark:text-teal-300'
                  : 'text-slate-700 hover:bg-slate-100/80 dark:text-slate-300 dark:hover:bg-slate-800/60'
              }`}
            >
              <button
                type="button"
                onclick={() => toggleTreeDir('')}
                aria-label="Toggle root"
                class="flex h-5 w-5 shrink-0 items-center justify-center rounded text-slate-400 hover:bg-slate-200/70 dark:hover:bg-slate-700"
              >
                <svg class={`h-3.5 w-3.5 transition-transform ${expandedDirs[''] ? 'rotate-90' : ''}`} viewBox="0 0 20 20" fill="currentColor">
                  <path fill-rule="evenodd" d="M7.21 14.77a.75.75 0 01.02-1.06L11.168 10 7.23 6.29a.75.75 0 111.04-1.08l4.5 4.25a.75.75 0 010 1.08l-4.5 4.25a.75.75 0 01-1.06-.02z" clip-rule="evenodd" />
                </svg>
              </button>
              <button type="button" onclick={() => openDir('')} class="flex flex-1 items-center gap-2 text-left">
                <svg class="h-4 w-4 shrink-0 text-teal-600 dark:text-teal-400" viewBox="0 0 24 24" fill="currentColor">
                  <path d="M10 4H4c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2h-8l-2-2z" />
                </svg>
                <span>Files</span>
              </button>
            </div>
            {#if expandedDirs['']}
              {@render treeBranch('', 1)}
            {/if}
          </div>
        </aside>

        <!-- Right Main Pane -->
        <div
          class="flex min-w-0 flex-1 flex-col"
          role="region" aria-label="Site files"
          oncontextmenu={(e) => openContextMenu(e, null)}
        >
          <!-- Top Breadcrumb & Toolbar -->
          <div class="flex flex-wrap items-center justify-between gap-3 border-b border-slate-200/80 px-5 py-3.5 dark:border-slate-800">
            <div class="flex min-w-0 flex-wrap items-center gap-1.5 text-sm">
              <button
                type="button"
                onclick={refreshFiles}
                title="Refresh"
                class="mr-1 rounded-lg border border-slate-200/80 p-1.5 text-slate-500 transition hover:bg-slate-100 hover:text-teal-700 dark:border-slate-700 dark:hover:bg-slate-800"
              >
                <svg class="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M23 4v6h-6M1 20v-6h6" />
                  <path stroke-linecap="round" stroke-linejoin="round" d="M3.51 9a9 9 0 0 1 14.85-3.36L23 10M1 14l4.64 4.36A9 9 0 0 0 20.49 15" />
                </svg>
              </button>
              <button type="button" onclick={() => openDir('')} class="font-semibold text-teal-700 hover:underline dark:text-teal-400">
                Files
              </button>
              {#if currentDir}
                {#each currentDir.split('/') as seg, idx}
                  {@const segPath = currentDir.split('/').slice(0, idx + 1).join('/')}
                  <span class="text-slate-400">/</span>
                  <button
                    type="button"
                    onclick={() => openDir(segPath)}
                    class="rounded px-1 py-0.5 font-mono text-xs font-medium text-slate-700 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800"
                  >
                    {seg}
                  </button>
                {/each}
              {/if}
            </div>

            <div class="flex flex-wrap items-center gap-2">
              {#if selectedPaths.length > 0}
                <div class="flex items-center gap-1.5 rounded-xl border border-slate-200 bg-slate-50 px-2.5 py-1 text-xs font-medium text-slate-700 dark:border-slate-700 dark:bg-slate-800/80 dark:text-slate-200">
                  <span>{selectedPaths.length} selected</span>
                  <button
                    type="button"
                    onclick={copySelected}
                    class="rounded-md border border-slate-300 bg-white px-2 py-0.5 font-semibold text-slate-700 hover:bg-slate-100 dark:border-slate-600 dark:bg-slate-700 dark:text-slate-100 dark:hover:bg-slate-600"
                  >
                    Copy
                  </button>
                  <button
                    type="button"
                    onclick={cutSelected}
                    class="rounded-md border border-slate-300 bg-white px-2 py-0.5 font-semibold text-slate-700 hover:bg-slate-100 dark:border-slate-600 dark:bg-slate-700 dark:text-slate-100 dark:hover:bg-slate-600"
                  >
                    Cut
                  </button>
                  <button
                    type="button"
                    onclick={compressSelected}
                    class="rounded-md bg-teal-700 px-2 py-0.5 font-semibold text-white hover:bg-teal-800"
                  >
                    Compress
                  </button>
                  <button
                    type="button"
                    onclick={openBulkDeleteModal}
                    class="rounded-md bg-rose-600 px-2 py-0.5 font-semibold text-white hover:bg-rose-700"
                  >
                    Delete
                  </button>
                  <button
                    type="button"
                    onclick={() => (selectedPaths = [])}
                    title="Clear selection"
                    class="px-1 text-slate-400 hover:text-slate-700 dark:hover:text-slate-200"
                  >
                    ×
                  </button>
                </div>
              {/if}
              {#if fileClipboard}
                <div class="flex items-center gap-1.5 rounded-xl border border-teal-200 bg-teal-50/80 px-2.5 py-1 text-xs font-medium text-teal-800 dark:border-teal-800 dark:bg-teal-950/60 dark:text-teal-300">
                  <span>{fileClipboard.mode === 'cut' ? 'Cut' : 'Copy'}: {fileClipboard.items.length === 1 ? fileClipboard.items[0].name : `${fileClipboard.items.length} items`}</span>
                  <button
                    type="button"
                    onclick={pasteItem}
                    class="rounded-md bg-teal-700 px-2 py-0.5 font-semibold text-white hover:bg-teal-800"
                  >
                    Paste
                  </button>
                  <button
                    type="button"
                    onclick={() => (fileClipboard = null)}
                    title="Clear clipboard"
                    class="px-1 text-teal-600 hover:text-rose-600"
                  >
                    ×
                  </button>
                </div>
              {/if}
              <input
                type="text"
                bind:value={fileSearch}
                placeholder="Filter files..."
                class="w-40 rounded-xl border border-slate-200 bg-slate-50/60 px-3 py-1.5 text-xs focus:border-teal-600 focus:outline-none dark:border-slate-700 dark:bg-slate-900"
              />
            </div>
          </div>

          {#if uploadingFiles}
            <div class="border-b border-slate-200/80 bg-teal-50/60 px-5 py-3 dark:border-slate-800 dark:bg-teal-950/30">
              <div class="mb-1.5 flex items-center justify-between gap-3 text-xs font-medium text-teal-800 dark:text-teal-300">
                <span class="truncate">Uploading {uploadLabel}... {#if uploadDetail}<span class="font-normal text-teal-700/80 dark:text-teal-300/80">({uploadDetail})</span>{/if}</span>
                <div class="flex shrink-0 items-center gap-2">
                  <span class="font-mono font-semibold tabular-nums">{uploadProgress ?? 0}%</span>
                  <button
                    type="button"
                    onclick={cancelUpload}
                    class="rounded-md border border-rose-300 bg-white px-2 py-0.5 text-[11px] font-semibold text-rose-600 transition hover:bg-rose-50 dark:border-rose-800 dark:bg-slate-900 dark:text-rose-400 dark:hover:bg-rose-950/40"
                  >
                    Cancel
                  </button>
                </div>
              </div>
              <div class="h-2 w-full overflow-hidden rounded-full bg-teal-100 dark:bg-slate-800">
                <div
                  class="h-full rounded-full bg-teal-600 transition-all duration-150"
                  style={`width: ${uploadProgress ?? 0}%`}
                ></div>
              </div>
            </div>
          {/if}

          {#if editingFile}
            <div class="space-y-3 p-5">
              <div class="flex items-center justify-between text-sm font-semibold">
                <span class="font-mono text-teal-700 dark:text-teal-400">Editing: {editingFile.path}</span>
                <div class="flex gap-2">
                  <button type="button" onclick={() => (editingFile = null)} class="rounded-lg border border-slate-200 px-3 py-1.5 text-xs font-medium text-slate-600 hover:bg-slate-50 dark:border-slate-700 dark:text-slate-300">Back to Files</button>
                  <button type="button" onclick={saveEditingFile} class="rounded-lg bg-teal-700 px-4 py-1.5 text-xs font-semibold text-white hover:bg-teal-800">Save File</button>
                </div>
              </div>
              <textarea rows="18" bind:value={editingFile.content} class="w-full rounded-xl border border-slate-200 bg-slate-950 p-4 font-mono text-xs leading-relaxed text-slate-100 dark:border-slate-700"></textarea>
            </div>
          {:else}
            <div class="min-h-[420px] flex-1 overflow-x-auto">
              <table class="w-full text-left text-sm">
                <thead>
                  <tr class="border-b border-slate-200/80 bg-slate-50/50 text-xs font-semibold uppercase tracking-wider text-slate-500 dark:border-slate-800 dark:bg-slate-900/40">
                    <th class="w-10 px-4 py-3">
                      <input
                        type="checkbox"
                        aria-label="Select all files"
                        checked={allFilteredSelected}
                        indeterminate={someFilteredSelected}
                        disabled={filteredFileEntries.length === 0}
                        onchange={toggleSelectAll}
                        class="h-4 w-4 cursor-pointer rounded border-slate-300 text-teal-700 focus:ring-teal-600 disabled:cursor-not-allowed disabled:opacity-40 dark:border-slate-600 dark:bg-slate-800"
                      />
                    </th>
                    <th class="px-5 py-3">Name</th>
                    <th class="px-4 py-3">Owner</th>
                    <th class="px-4 py-3">Permissions</th>
                    <th class="px-4 py-3">Size</th>
                    <th class="px-5 py-3">Date</th>
                  </tr>
                </thead>
                <tbody>
                  {#if filteredFileEntries.length === 0}
                    <tr>
                      <td colspan="6" class="px-5 py-16 text-center text-sm text-slate-400">
                        This folder is empty. Right-click anywhere here or use <strong>Add New</strong> to create or upload files.
                      </td>
                    </tr>
                  {/if}
                  {#each filteredFileEntries as item}
                    {@const isChecked = selectedPaths.includes(item.path)}
                    <tr
                      onclick={() => (selectedFilePath = item.path)}
                      ondblclick={() => (item.is_dir ? openDir(item.path) : openFile(item.path))}
                      oncontextmenu={(e) => openContextMenu(e, item)}
                      class={`cursor-pointer select-none border-b border-slate-100 last:border-b-0 transition dark:border-slate-800/60 ${
                        selectedFilePath === item.path || isChecked
                          ? 'bg-teal-50/80 dark:bg-teal-950/40'
                          : 'hover:bg-slate-50/80 dark:hover:bg-slate-800/30'
                      } ${fileClipboard?.mode === 'cut' && fileClipboard.items.some((c) => c.path === item.path) ? 'opacity-50' : ''}`}
                    >
                      <td class="w-10 px-4 py-2.5" onclick={(e) => e.stopPropagation()}>
                        <input
                          type="checkbox"
                          aria-label={`Select ${item.name}`}
                          checked={isChecked}
                          onchange={() => toggleSelectItem(item.path)}
                          class="h-4 w-4 cursor-pointer rounded border-slate-300 text-teal-700 focus:ring-teal-600 dark:border-slate-600 dark:bg-slate-800"
                        />
                      </td>
                      <td class="px-5 py-2.5 font-medium">
                        <div class="flex items-center gap-2.5">
                          {#if item.is_dir}
                            <svg class="h-4 w-4 shrink-0 text-amber-500" viewBox="0 0 24 24" fill="currentColor">
                              <path d="M10 4H4c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2h-8l-2-2z" />
                            </svg>
                            <button
                              type="button"
                              onclick={(e) => { e.stopPropagation(); openDir(item.path); }}
                              class="font-semibold text-slate-800 hover:text-teal-700 hover:underline dark:text-slate-100 dark:hover:text-teal-400"
                            >
                              {item.name}
                            </button>
                          {:else}
                            <svg class="h-4 w-4 shrink-0 text-slate-400" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                              <path stroke-linecap="round" stroke-linejoin="round" d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
                              <path stroke-linecap="round" stroke-linejoin="round" d="M14 2v6h6" />
                            </svg>
                            <button
                              type="button"
                              onclick={(e) => { e.stopPropagation(); openFile(item.path); }}
                              class="text-slate-700 hover:text-teal-700 hover:underline dark:text-slate-200 dark:hover:text-teal-400"
                            >
                              {item.name}
                            </button>
                          {/if}
                        </div>
                      </td>
                      <td class="px-4 py-2.5 font-mono text-xs text-slate-500 dark:text-slate-400">{item.owner || `${site.site_user}:${site.site_user}`}</td>
                      <td class="px-4 py-2.5 font-mono text-xs text-slate-600 dark:text-slate-300">{item.permissions}</td>
                      <td class="px-4 py-2.5 font-mono text-xs tabular-nums text-slate-500">{item.is_dir ? '-' : formatBytes(item.size)}</td>
                      <td class="px-5 py-2.5 font-mono text-xs text-slate-500 dark:text-slate-400">{formatFileDate(item.modified)}</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}
        </div>
      </div>
    </div>

    <!-- Floating Right-Click Context Menu -->
    {#if contextMenu}
      <div
        data-file-menu
        oncontextmenu={(e) => e.preventDefault()}
        role="menu"
        tabindex="-1"
        style={`left: ${contextMenu.x}px; top: ${contextMenu.y}px;`}
        class="fixed z-50 w-56 overflow-hidden rounded-xl border border-slate-200/90 bg-white py-1.5 text-sm shadow-2xl dark:border-slate-700 dark:bg-[#11191D]"
      >
        {#if contextMenu.item}
          {@const ctx = contextMenu.item}
          {#if !ctx.is_dir}
            <button type="button" onclick={() => openFile(ctx.path)} class="flex w-full items-center justify-between px-3.5 py-2 text-left text-slate-700 hover:bg-teal-50 hover:text-teal-800 dark:text-slate-200 dark:hover:bg-slate-800">
              <span>Edit File</span>
            </button>
            <button
              type="button"
              onclick={() => downloadItem(ctx.path)}
              class="flex w-full items-center justify-between px-3.5 py-2 text-left text-slate-700 hover:bg-teal-50 hover:text-teal-800 dark:text-slate-200 dark:hover:bg-slate-800"
            >
              <span>Download</span>
            </button>
            <div class="my-1 border-t border-slate-100 dark:border-slate-800"></div>
          {/if}
          <button type="button" onclick={() => openChmodModal(ctx)} class="flex w-full items-center justify-between px-3.5 py-2 text-left text-slate-700 hover:bg-teal-50 hover:text-teal-800 dark:text-slate-200 dark:hover:bg-slate-800">
            <span>Change Permissions</span>
          </button>
          <button type="button" onclick={() => compressItem(ctx.path)} class="flex w-full items-center justify-between px-3.5 py-2 text-left text-slate-700 hover:bg-teal-50 hover:text-teal-800 dark:text-slate-200 dark:hover:bg-slate-800">
            <span>Compress</span>
          </button>
          {#if !ctx.is_dir && (ctx.name.toLowerCase().endsWith('.zip') || ctx.name.toLowerCase().endsWith('.tar.gz') || ctx.name.toLowerCase().endsWith('.tgz'))}
            <button type="button" onclick={() => extractItem(ctx.path)} class="flex w-full items-center justify-between px-3.5 py-2 text-left font-medium text-emerald-700 hover:bg-emerald-50 dark:text-emerald-400 dark:hover:bg-slate-800">
              <span>Extract Archive</span>
            </button>
          {/if}
          <div class="my-1 border-t border-slate-100 dark:border-slate-800"></div>
          <button type="button" onclick={() => copyItem(ctx)} class="flex w-full items-center justify-between px-3.5 py-2 text-left text-slate-700 hover:bg-teal-50 hover:text-teal-800 dark:text-slate-200 dark:hover:bg-slate-800">
            <span>Copy</span>
            <span class="text-xs text-slate-400">Ctrl+C</span>
          </button>
          <button type="button" onclick={() => cutItem(ctx)} class="flex w-full items-center justify-between px-3.5 py-2 text-left text-slate-700 hover:bg-teal-50 hover:text-teal-800 dark:text-slate-200 dark:hover:bg-slate-800">
            <span>Cut</span>
            <span class="text-xs text-slate-400">Ctrl+X</span>
          </button>
          <button
            type="button"
            disabled={!fileClipboard}
            onclick={pasteItem}
            class="flex w-full items-center justify-between px-3.5 py-2 text-left text-slate-700 hover:bg-teal-50 hover:text-teal-800 disabled:cursor-not-allowed disabled:opacity-40 dark:text-slate-200 dark:hover:bg-slate-800"
          >
            <span>Paste</span>
            <span class="text-xs text-slate-400">Ctrl+V</span>
          </button>
          <div class="my-1 border-t border-slate-100 dark:border-slate-800"></div>
          <button type="button" onclick={() => openRenameModal(ctx)} class="flex w-full items-center justify-between px-3.5 py-2 text-left text-slate-700 hover:bg-teal-50 hover:text-teal-800 dark:text-slate-200 dark:hover:bg-slate-800">
            <span>Rename</span>
            <span class="text-xs text-slate-400">Ctrl+R</span>
          </button>
          <button type="button" onclick={() => openDeleteModal(ctx)} class="flex w-full items-center justify-between px-3.5 py-2 text-left text-rose-600 hover:bg-rose-50 dark:text-rose-400 dark:hover:bg-rose-950/30">
            <span>Delete</span>
            <span class="text-xs opacity-70">Del / ⌫</span>
          </button>
        {:else}
          <button
            type="button"
            disabled={!fileClipboard}
            onclick={pasteItem}
            class="flex w-full items-center justify-between px-3.5 py-2 text-left text-slate-700 hover:bg-teal-50 hover:text-teal-800 disabled:cursor-not-allowed disabled:opacity-40 dark:text-slate-200 dark:hover:bg-slate-800"
          >
            <span>Paste</span>
            <span class="text-xs text-slate-400">Ctrl+V</span>
          </button>
          <div class="my-1 border-t border-slate-100 dark:border-slate-800"></div>
          <button type="button" onclick={() => { contextMenu = null; showNewFileModal = true; }} class="flex w-full items-center px-3.5 py-2 text-left text-slate-700 hover:bg-teal-50 dark:text-slate-200 dark:hover:bg-slate-800">Add new file</button>
          <button type="button" onclick={() => { contextMenu = null; showNewFolderModal = true; }} class="flex w-full items-center px-3.5 py-2 text-left text-slate-700 hover:bg-teal-50 dark:text-slate-200 dark:hover:bg-slate-800">Add new folder</button>
          <button type="button" onclick={() => { contextMenu = null; fileUploadInput?.click(); }} class="flex w-full items-center px-3.5 py-2 text-left text-slate-700 hover:bg-teal-50 dark:text-slate-200 dark:hover:bg-slate-800">Upload file</button>
          <button type="button" onclick={() => { contextMenu = null; refreshFiles(); }} class="flex w-full items-center px-3.5 py-2 text-left text-slate-700 hover:bg-teal-50 dark:text-slate-200 dark:hover:bg-slate-800">Refresh</button>
        {/if}
      </div>
    {/if}

    {#if showNewFileModal}
      <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-xs" role="dialog" aria-modal="true">
        <div class="w-full max-w-md overflow-hidden rounded-2xl border border-slate-200/80 bg-white shadow-2xl dark:border-slate-800 dark:bg-[#11191D]">
          <div class="flex items-center justify-between bg-gradient-to-r from-[#0B1F24] via-[#0F2D33] to-[#114247] px-6 py-4 text-white">
            <h3 class="text-lg font-bold">Add New File</h3>
            <button type="button" onclick={() => (showNewFileModal = false)} class="rounded-lg bg-white/10 px-3 py-1 text-sm text-teal-100 hover:bg-white/20">Close</button>
          </div>
          <form onsubmit={createEmptyFile} class="space-y-4 p-6">
            <div>
              <label for="newfilename" class="block text-sm font-medium text-slate-700 dark:text-slate-300">File Name</label>
              <input id="newfilename" type="text" required bind:value={newFileName} placeholder="index.php" class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900" />
            </div>
            <div class="flex justify-end gap-2.5">
              <button type="button" onclick={() => (showNewFileModal = false)} class="rounded-xl border border-slate-200 px-4 py-2 text-sm font-medium dark:border-slate-700">Cancel</button>
              <button type="submit" class="rounded-xl bg-teal-700 px-4 py-2 text-sm font-semibold text-white hover:bg-teal-800">Create File</button>
            </div>
          </form>
        </div>
      </div>
    {/if}

    {#if showNewFolderModal}
      <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-xs" role="dialog" aria-modal="true">
        <div class="w-full max-w-md overflow-hidden rounded-2xl border border-slate-200/80 bg-white shadow-2xl dark:border-slate-800 dark:bg-[#11191D]">
          <div class="flex items-center justify-between bg-gradient-to-r from-[#0B1F24] via-[#0F2D33] to-[#114247] px-6 py-4 text-white">
            <h3 class="text-lg font-bold">Add New Folder</h3>
            <button type="button" onclick={() => (showNewFolderModal = false)} class="rounded-lg bg-white/10 px-3 py-1 text-sm text-teal-100 hover:bg-white/20">Close</button>
          </div>
          <form onsubmit={createFolder} class="space-y-4 p-6">
            <div>
              <label for="newfoldername" class="block text-sm font-medium text-slate-700 dark:text-slate-300">Folder Name</label>
              <input id="newfoldername" type="text" required bind:value={newFolderName} placeholder="assets" class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900" />
            </div>
            <div class="flex justify-end gap-2.5">
              <button type="button" onclick={() => (showNewFolderModal = false)} class="rounded-xl border border-slate-200 px-4 py-2 text-sm font-medium dark:border-slate-700">Cancel</button>
              <button type="submit" class="rounded-xl bg-teal-700 px-4 py-2 text-sm font-semibold text-white hover:bg-teal-800">Create Folder</button>
            </div>
          </form>
        </div>
      </div>
    {/if}

    {#if renameModal}
      <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-xs" role="dialog" aria-modal="true">
        <div class="w-full max-w-md overflow-hidden rounded-2xl border border-slate-200/80 bg-white shadow-2xl dark:border-slate-800 dark:bg-[#11191D]">
          <div class="flex items-center justify-between bg-gradient-to-r from-[#0B1F24] via-[#0F2D33] to-[#114247] px-6 py-4 text-white">
            <h3 class="text-lg font-bold">Rename</h3>
            <button type="button" onclick={() => (renameModal = null)} class="rounded-lg bg-white/10 px-3 py-1 text-sm text-teal-100 hover:bg-white/20">Close</button>
          </div>
          <form onsubmit={submitRename} class="space-y-4 p-6">
            <div>
              <label for="renameinput" class="block text-sm font-medium text-slate-700 dark:text-slate-300">New Name</label>
              <input id="renameinput" type="text" required bind:value={renameModal.newName} class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 font-mono text-sm dark:border-slate-700 dark:bg-slate-900" />
            </div>
            <div class="flex justify-end gap-2.5">
              <button type="button" onclick={() => (renameModal = null)} class="rounded-xl border border-slate-200 px-4 py-2 text-sm font-medium dark:border-slate-700">Cancel</button>
              <button type="submit" class="rounded-xl bg-teal-700 px-4 py-2 text-sm font-semibold text-white hover:bg-teal-800">Save Name</button>
            </div>
          </form>
        </div>
      </div>
    {/if}

    {#if chmodModal}
      <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-xs" role="dialog" aria-modal="true">
        <div class="w-full max-w-md overflow-hidden rounded-2xl border border-slate-200/80 bg-white shadow-2xl dark:border-slate-800 dark:bg-[#11191D]">
          <div class="flex items-center justify-between bg-gradient-to-r from-[#0B1F24] via-[#0F2D33] to-[#114247] px-6 py-4 text-white">
            <h3 class="text-lg font-bold">Change Permissions</h3>
            <button type="button" onclick={() => (chmodModal = null)} class="rounded-lg bg-white/10 px-3 py-1 text-sm text-teal-100 hover:bg-white/20">Close</button>
          </div>
          <form onsubmit={submitChmod} class="space-y-4 p-6">
            <div class="rounded-xl bg-slate-50 px-3.5 py-2 font-mono text-xs text-slate-600 dark:bg-slate-900 dark:text-slate-300">
              {chmodModal.item.path}
            </div>
            <div class="grid grid-cols-3 gap-3 text-xs">
              <div class="rounded-xl border border-slate-200 p-3 dark:border-slate-800">
                <div class="mb-2 font-semibold text-slate-700 dark:text-slate-200">Owner</div>
                <label class="flex items-center gap-2 py-0.5"><input type="checkbox" checked={hasPermBit(0o400)} onchange={() => togglePermBit(0o400)} /> Read</label>
                <label class="flex items-center gap-2 py-0.5"><input type="checkbox" checked={hasPermBit(0o200)} onchange={() => togglePermBit(0o200)} /> Write</label>
                <label class="flex items-center gap-2 py-0.5"><input type="checkbox" checked={hasPermBit(0o100)} onchange={() => togglePermBit(0o100)} /> Execute</label>
              </div>
              <div class="rounded-xl border border-slate-200 p-3 dark:border-slate-800">
                <div class="mb-2 font-semibold text-slate-700 dark:text-slate-200">Group</div>
                <label class="flex items-center gap-2 py-0.5"><input type="checkbox" checked={hasPermBit(0o040)} onchange={() => togglePermBit(0o040)} /> Read</label>
                <label class="flex items-center gap-2 py-0.5"><input type="checkbox" checked={hasPermBit(0o020)} onchange={() => togglePermBit(0o020)} /> Write</label>
                <label class="flex items-center gap-2 py-0.5"><input type="checkbox" checked={hasPermBit(0o010)} onchange={() => togglePermBit(0o010)} /> Execute</label>
              </div>
              <div class="rounded-xl border border-slate-200 p-3 dark:border-slate-800">
                <div class="mb-2 font-semibold text-slate-700 dark:text-slate-200">Public</div>
                <label class="flex items-center gap-2 py-0.5"><input type="checkbox" checked={hasPermBit(0o004)} onchange={() => togglePermBit(0o004)} /> Read</label>
                <label class="flex items-center gap-2 py-0.5"><input type="checkbox" checked={hasPermBit(0o002)} onchange={() => togglePermBit(0o002)} /> Write</label>
                <label class="flex items-center gap-2 py-0.5"><input type="checkbox" checked={hasPermBit(0o001)} onchange={() => togglePermBit(0o001)} /> Execute</label>
              </div>
            </div>
            <div>
              <label for="chmodoctal" class="block text-sm font-medium text-slate-700 dark:text-slate-300">Octal Mode</label>
              <input id="chmodoctal" type="text" required pattern={'[0-7]{3,4}'} bind:value={chmodModal.mode} placeholder="0755" class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 font-mono text-sm dark:border-slate-700 dark:bg-slate-900" />
            </div>
            {#if chmodModal.item.is_dir}
              <label class="flex items-center gap-2 text-sm text-slate-700 dark:text-slate-300">
                <input type="checkbox" bind:checked={chmodModal.recursive} />
                <span>Apply recursively to subdirectories and files</span>
              </label>
            {/if}
            <div class="flex justify-end gap-2.5">
              <button type="button" onclick={() => (chmodModal = null)} class="rounded-xl border border-slate-200 px-4 py-2 text-sm font-medium dark:border-slate-700">Cancel</button>
              <button type="submit" class="rounded-xl bg-teal-700 px-4 py-2 text-sm font-semibold text-white hover:bg-teal-800">Apply Permissions</button>
            </div>
          </form>
        </div>
      </div>
    {/if}

    {#if deleteModal}
      <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-xs" role="dialog" aria-modal="true">
        <div class="w-full max-w-md overflow-hidden rounded-2xl border border-slate-200/80 bg-white shadow-2xl dark:border-slate-800 dark:bg-[#11191D]">
          <div class="flex items-center justify-between bg-rose-700 px-6 py-4 text-white">
            <h3 class="text-lg font-bold">Confirm Delete</h3>
            <button type="button" onclick={() => (deleteModal = null)} class="rounded-lg bg-white/10 px-3 py-1 text-sm hover:bg-white/20">Close</button>
          </div>
          <div class="space-y-4 p-6">
            <p class="text-sm text-slate-700 dark:text-slate-300">
              {#if deleteModal.items && deleteModal.items.length > 1}
                Are you sure you want to permanently delete <strong>{deleteModal.items.length} selected items</strong>?
              {:else if deleteModal.item}
                Are you sure you want to permanently delete <strong class="font-mono">{deleteModal.item.name}</strong>?
              {/if}
            </p>
            <div class="flex justify-end gap-2.5">
              <button type="button" onclick={() => (deleteModal = null)} class="rounded-xl border border-slate-200 px-4 py-2 text-sm font-medium dark:border-slate-700">Cancel</button>
              <button type="button" onclick={confirmDelete} class="rounded-xl bg-rose-600 px-4 py-2 text-sm font-semibold text-white hover:bg-rose-700">Delete</button>
            </div>
          </div>
        </div>
      </div>
    {/if}

  <!-- Tab 8: Cron Jobs -->
  {:else if activeTab === 'crons'}
    <div class="space-y-4 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
      <h2 class="text-base font-semibold">Cron Jobs</h2>
      <div class="grid gap-2 md:grid-cols-4">
        <select bind:value={cronPreset} class="rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800">
          <option value="* * * * *">Every Minute (* * * * *)</option>
          <option value="0 * * * *">Hourly (0 * * * *)</option>
          <option value="0 0 * * *">Daily (0 0 * * *)</option>
          <option value="0 0 * * 0">Weekly (0 0 * * 0)</option>
          <option value="0 0 1 * *">Monthly (0 0 1 * *)</option>
        </select>
        <input type="text" placeholder="Schedule expression" bind:value={cronPreset} class="rounded-xl border border-slate-200 px-3 py-2 font-mono text-sm dark:border-slate-700 dark:bg-slate-800" />
        <input type="text" placeholder="Command (e.g. php artisan schedule:run)" bind:value={cronCommand} class="rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
        <button type="button" onclick={addCron} class="rounded-xl bg-teal-700 px-4 py-2 text-sm font-medium text-white">Add Cron Job</button>
      </div>
      {#each crons as c}
        <div class="flex items-center justify-between rounded border border-slate-200 p-3 text-sm dark:border-slate-800">
          <div>
            <code class="rounded bg-slate-100 px-2 py-0.5 text-xs dark:bg-slate-800">{c.schedule}</code>
            <span class="ml-2 font-mono text-xs">{c.command}</span>
          </div>
          <button type="button" onclick={() => removeCron(c.id)} class="text-xs text-rose-600 hover:underline">Delete</button>
        </div>
      {/each}
    </div>

  <!-- Tab 9: Varnish Cache -->
  {:else if activeTab === 'varnish'}
    <div class="space-y-4 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h2 class="text-base font-semibold">Varnish Cache</h2>
        <div class="flex gap-2">
          <input type="text" bind:value={purgeTarget} placeholder="all or /url" class="rounded-xl border border-slate-200 px-2.5 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-800" />
          <button type="button" onclick={purgeVarnish} class="rounded bg-amber-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-amber-700">Purge Cache</button>
        </div>
      </div>
      <div class="grid gap-4 md:grid-cols-2">
        <label class="flex items-center gap-2 text-sm">
          <input type="checkbox" bind:checked={varnishCfg.enabled} /> Enable Varnish Cache
        </label>
        <div>
          <label for="vttl" class="block text-xs font-medium">Cache Lifetime (seconds)</label>
          <input id="vttl" type="number" bind:value={varnishCfg.cache_lifetime} class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
        </div>
        <div>
          <label for="vparams" class="block text-xs font-medium">Excluded GET Params (comma separated)</label>
          <input id="vparams" type="text" bind:value={varnishExParamsText} class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
        </div>
        <div>
          <label for="vexcl" class="block text-xs font-medium">Excluded URLs / Paths (per line)</label>
          <textarea id="vexcl" rows="3" bind:value={varnishExcludesText} class="mt-1 w-full rounded-xl border border-slate-200 p-2 font-mono text-xs dark:border-slate-700 dark:bg-slate-800"></textarea>
        </div>
      </div>
      <button type="button" onclick={saveVarnish} class="rounded-xl bg-teal-700 px-4 py-2 text-sm font-medium text-white">Save Varnish Settings</button>
    </div>

  <!-- Tab 10: Logs -->
  {:else if activeTab === 'logs'}
    <div class="space-y-3 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
      <div class="flex flex-wrap items-center gap-2">
        <select bind:value={logType} onchange={() => loadTabData('logs')} class="rounded-xl border border-slate-200 px-3 py-1.5 text-sm dark:border-slate-700 dark:bg-slate-800">
          <option value="nginx_access">NGINX Access Log</option>
          <option value="nginx_error">NGINX Error Log</option>
          <option value="php_error">PHP-FPM Error Log</option>
        </select>
        <input type="text" placeholder="Filter log lines..." bind:value={logFilter} class="rounded-xl border border-slate-200 px-3 py-1.5 text-sm dark:border-slate-700 dark:bg-slate-800" />
        <button type="button" onclick={() => loadTabData('logs')} class="rounded-xl bg-teal-700 px-3 py-1.5 text-sm text-white">Refresh</button>
      </div>
      <pre class="max-h-96 overflow-auto rounded bg-slate-950 p-3 font-mono text-xs text-slate-200">{logContent || 'No log entries recorded yet.'}</pre>
    </div>
  {/if}
</div>
