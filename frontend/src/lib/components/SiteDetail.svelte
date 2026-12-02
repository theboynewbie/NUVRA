<script lang="ts">
  import { api, getToken } from '../api';
  import PasswordInput from './PasswordInput.svelte';

  interface Props {
    site: any;
    onBack: () => void;
    onNotify: (msg: string, isError?: boolean) => void;
    onSiteUpdated: (site: any) => void;
  }

  let { site, onBack, onNotify, onSiteUpdated }: Props = $props();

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

  let activeTab = $state<string>('vhost');
  let busy = $state(false);

  // 1. Vhost
  let vhostContent = $state(site.vhost_content || '');
  let http3Enabled = $state(Boolean(site.http3_enabled));

  // 2. Settings
  let aliasesText = $state((site.aliases || []).join(', '));
  let appPort = $state(site.app_port || 3000);
  let proxyUrl = $state(site.proxy_url || '');
  let runtimeVersion = $state(site.runtime_version || '22');
  let pagespeedEnabled = $state(Boolean(site.pagespeed_enabled));
  let phpSettings = $state(
    site.php_settings
      ? { ...site.php_settings }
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
  let newDbUser = $state('');
  let newDbPass = $state('');
  let addDbUserTarget = $state('');
  let extraDbUsername = $state('');
  let extraDbPassword = $state('');
  let extraDbPriv = $state<'read_write' | 'read_only'>('read_write');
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
  let secBasicEnabled = $state(Boolean(site.security?.basic_auth_enabled));
  let secBasicUser = $state(site.security?.basic_auth_user || '');
  let secBasicPass = $state('');
  let ipBlockText = $state((site.security?.ip_blocklist || []).join('\n'));
  let botBlockText = $state((site.security?.bot_blocklist || []).join('\n'));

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
  let editingFile = $state<{ path: string; content: string } | null>(null);
  let showAddMenu = $state(false);
  let showNewFileModal = $state(false);
  let showNewFolderModal = $state(false);
  let uploadingFiles = $state(false);
  let fileUploadInput = $state<HTMLInputElement | null>(null);
  let newFolderName = $state('');
  let newFileName = $state('');

  function formatBytes(bytes: number): string {
    if (!bytes || bytes < 1024) return `${bytes || 0} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  }

  // 8. Crons
  let crons = $state<any[]>([]);
  let cronPreset = $state('0 * * * *');
  let cronCommand = $state('');

  // 9. Varnish
  let varnishCfg = $state(
    site.varnish
      ? { ...site.varnish }
      : { enabled: false, cache_lifetime: 3600, excluded_params: ['utm_source'], excludes: ['/wp-admin'] }
  );
  let varnishExParamsText = $state((varnishCfg.excluded_params || []).join(', '));
  let varnishExcludesText = $state((varnishCfg.excludes || []).join('\n'));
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
      } else if (tab === 'ssl') {
        certs = await api(`/sites/${site.id}/ssl`);
      } else if (tab === 'ssh') {
        sshUsers = await api(`/sites/${site.id}/ssh`);
        ftpUsers = await api(`/sites/${site.id}/ftp`);
      } else if (tab === 'files') {
        fileEntries = await api(`/sites/${site.id}/files?path=${encodeURIComponent(currentDir)}`);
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

  async function saveVhost() {
    busy = true;
    try {
      const res = await api(`/sites/${site.id}/vhost`, {
        method: 'PUT',
        body: JSON.stringify({ vhost_content: vhostContent, http3_enabled: http3Enabled }),
      });
      onSiteUpdated(res.site);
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
        aliases: aliasesText.split(',').map((s) => s.trim()).filter(Boolean),
        pagespeed_enabled: pagespeedEnabled,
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
        body: JSON.stringify({ name: newDbName, username: newDbUser, password: newDbPass }),
      });
      newDbName = '';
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
          ip_blocklist: ipBlockText.split('\n').map((s) => s.trim()).filter(Boolean),
          bot_blocklist: botBlockText.split('\n').map((s) => s.trim()).filter(Boolean),
        }),
      });
      secBasicPass = '';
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

  async function openDir(path: string) {
    currentDir = path;
    editingFile = null;
    await loadTabData('files');
  }

  async function openFile(path: string) {
    try {
      const res = await api(`/sites/${site.id}/files/content?path=${encodeURIComponent(path)}`);
      editingFile = { path: res.path, content: res.content };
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
      await loadTabData('files');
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
      await loadTabData('files');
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
      await loadTabData('files');
      onNotify('File created');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function uploadFiles(e: Event) {
    const input = e.target as HTMLInputElement;
    if (!input.files?.length) return;
    const form = new FormData();
    for (const f of input.files) form.append('file', f);
    uploadingFiles = true;
    try {
      await api(`/sites/${site.id}/files/upload?path=${encodeURIComponent(currentDir)}`, {
        method: 'POST',
        body: form,
      });
      await loadTabData('files');
      onNotify('File uploaded');
    } catch (err: any) {
      onNotify(err.message, true);
    } finally {
      uploadingFiles = false;
      input.value = '';
    }
  }

  async function removeFile(path: string) {
    try {
      await api(`/sites/${site.id}/files?path=${encodeURIComponent(path)}`, { method: 'DELETE' });
      await loadTabData('files');
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function compressItem(path: string) {
    try {
      await api(`/sites/${site.id}/files/compress`, {
        method: 'POST',
        body: JSON.stringify({ paths: [path], dest: `${path}.zip`, format: 'zip' }),
      });
      await loadTabData('files');
      onNotify(`Compressed to ${path}.zip`);
    } catch (e: any) {
      onNotify(e.message, true);
    }
  }

  async function extractItem(path: string) {
    try {
      await api(`/sites/${site.id}/files/extract`, {
        method: 'POST',
        body: JSON.stringify({ archive: path, dest: currentDir || '.' }),
      });
      await loadTabData('files');
      onNotify(`Extracted ${path}`);
    } catch (e: any) {
      onNotify(e.message, true);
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
        excluded_params: varnishExParamsText.split(',').map((s) => s.trim()).filter(Boolean),
        excludes: varnishExcludesText.split('\n').map((s) => s.trim()).filter(Boolean),
      };
      const updated = await api(`/sites/${site.id}/varnish`, {
        method: 'PUT',
        body: JSON.stringify(payload),
      });
      varnishCfg = updated;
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
        onclick={() => (activeTab = t.id)}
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
        onclick={saveVhost}
        class="rounded-xl bg-teal-700 px-4 py-2 text-sm font-medium text-white hover:bg-teal-800 disabled:opacity-50"
      >
        {busy ? 'Validating & Reloading...' : 'Save & Reload NGINX'}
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
            <input type="checkbox" bind:checked={pagespeedEnabled} /> Enable PageSpeed
          </label>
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
                  <th class="px-6 py-3.5">Charset</th>
                  <th class="px-6 py-3.5 text-right">Action</th>
                </tr>
              </thead>
              <tbody>
                {#each databases as db}
                  <tr class="border-b border-slate-100 last:border-b-0 hover:bg-slate-50/70 dark:border-slate-800/60 dark:hover:bg-slate-800/30">
                    <td class="px-6 py-4 font-semibold text-slate-900 dark:text-white">{db.name}</td>
                    <td class="px-6 py-4 font-mono text-xs text-slate-500 dark:text-slate-400">{db.charset}</td>
                    <td class="px-6 py-4 text-right space-x-4">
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
    <div class="space-y-4 rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
      <div class="flex flex-wrap items-center justify-between gap-3 border-b border-slate-200/80 pb-4 dark:border-slate-800">
        <div class="flex items-center gap-2 text-sm font-medium">
          <button type="button" onclick={() => openDir('')} class="font-semibold text-teal-700 hover:underline dark:text-teal-400">root</button>
          {#if currentDir}
            <span class="font-mono text-slate-600 dark:text-slate-300">/ {currentDir}</span>
          {/if}
        </div>

        <div class="relative">
          <input bind:this={fileUploadInput} type="file" multiple class="hidden" onchange={uploadFiles} />
          <button
            type="button"
            disabled={uploadingFiles}
            onclick={() => (showAddMenu = !showAddMenu)}
            class="inline-flex items-center gap-2 rounded-xl bg-teal-700 px-4 py-2 text-sm font-semibold text-white shadow-xs transition hover:bg-teal-800 disabled:opacity-50"
          >
            <span>{uploadingFiles ? 'Uploading...' : 'Add New'}</span>
            <svg class="h-4 w-4" viewBox="0 0 20 20" fill="currentColor">
              <path fill-rule="evenodd" d="M5.23 7.21a.75.75 0 011.06.02L10 11.168l3.71-3.938a.75.75 0 111.08 1.04l-4.25 4.5a.75.75 0 01-1.08 0l-4.25-4.5a.75.75 0 01.02-1.06z" clip-rule="evenodd" />
            </svg>
          </button>

          {#if showAddMenu}
            <div class="absolute right-0 z-20 mt-2 w-52 overflow-hidden rounded-xl border border-slate-200/80 bg-white py-1.5 shadow-xl dark:border-slate-700 dark:bg-[#11191D]">
              <button
                type="button"
                onclick={() => {
                  showAddMenu = false;
                  showNewFileModal = true;
                }}
                class="flex w-full items-center gap-3 px-4 py-2.5 text-left text-sm font-medium text-slate-700 transition hover:bg-teal-50 hover:text-teal-800 dark:text-slate-200 dark:hover:bg-slate-800"
              >
                <svg class="h-4 w-4 text-slate-400" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
                  <path stroke-linecap="round" stroke-linejoin="round" d="M14 2v6h6M12 18v-6M9 15h6" />
                </svg>
                <span>Add new file</span>
              </button>
              <button
                type="button"
                onclick={() => {
                  showAddMenu = false;
                  showNewFolderModal = true;
                }}
                class="flex w-full items-center gap-3 px-4 py-2.5 text-left text-sm font-medium text-slate-700 transition hover:bg-teal-50 hover:text-teal-800 dark:text-slate-200 dark:hover:bg-slate-800"
              >
                <svg class="h-4 w-4 text-slate-400" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
                  <path stroke-linecap="round" stroke-linejoin="round" d="M12 11v6M9 14h6" />
                </svg>
                <span>Add new folder</span>
              </button>
              <button
                type="button"
                onclick={() => {
                  showAddMenu = false;
                  fileUploadInput?.click();
                }}
                class="flex w-full items-center gap-3 px-4 py-2.5 text-left text-sm font-medium text-slate-700 transition hover:bg-teal-50 hover:text-teal-800 dark:text-slate-200 dark:hover:bg-slate-800"
              >
                <svg class="h-4 w-4 text-slate-400" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M17 8l-5-5-5 5M12 3v12" />
                </svg>
                <span>Upload file</span>
              </button>
            </div>
          {/if}
        </div>
      </div>

      {#if editingFile}
        <div class="space-y-2 pt-2">
          <div class="flex items-center justify-between text-sm font-semibold">
            <span>Editing: {editingFile.path}</span>
            <button type="button" onclick={() => (editingFile = null)} class="text-slate-500 hover:underline">Close</button>
          </div>
          <textarea rows="16" bind:value={editingFile.content} class="w-full rounded-xl border border-slate-200 bg-slate-950 p-3.5 font-mono text-sm text-slate-100 dark:border-slate-700"></textarea>
          <button type="button" onclick={saveEditingFile} class="rounded-xl bg-teal-700 px-4 py-2 text-sm font-semibold text-white hover:bg-teal-800">Save File</button>
        </div>
      {:else}
        <div class="overflow-x-auto">
          <table class="w-full text-left text-sm">
            <thead>
              <tr class="border-b border-slate-200/80 text-xs font-semibold uppercase tracking-wider text-slate-500 dark:border-slate-800">
                <th class="py-3">Name</th>
                <th class="py-3">Size</th>
                <th class="py-3">Perms</th>
                <th class="py-3 text-right">Actions</th>
              </tr>
            </thead>
            <tbody>
              {#each fileEntries as item}
                <tr class="border-b border-slate-100 last:border-b-0 hover:bg-slate-50/70 dark:border-slate-800/60 dark:hover:bg-slate-800/30">
                  <td class="py-3 font-medium">
                    {#if item.is_dir}
                      <button type="button" onclick={() => openDir(item.path)} class="font-semibold text-teal-700 hover:underline dark:text-teal-400">[{item.name}]</button>
                    {:else}
                      <button type="button" onclick={() => openFile(item.path)} class="hover:underline">{item.name}</button>
                    {/if}
                  </td>
                  <td class="py-3 font-mono text-xs tabular-nums text-slate-500">{item.is_dir ? '-' : formatBytes(item.size)}</td>
                  <td class="py-3 font-mono text-xs text-slate-500">{item.permissions}</td>
                  <td class="py-3 text-right space-x-3">
                    {#if !item.is_dir}
                      <a href={`/api/sites/${site.id}/files/download?path=${encodeURIComponent(item.path)}&token=${getToken()}`} class="font-medium text-teal-700 hover:underline dark:text-teal-400">Download</a>
                    {/if}
                    <button type="button" onclick={() => compressItem(item.path)} class="font-medium text-slate-600 hover:underline dark:text-slate-300">Zip</button>
                    {#if item.name.toLowerCase().endsWith('.zip') || item.name.toLowerCase().endsWith('.tar.gz') || item.name.toLowerCase().endsWith('.tgz')}
                      <button type="button" onclick={() => extractItem(item.path)} class="font-semibold text-emerald-600 hover:underline">Extract</button>
                    {/if}
                    <button type="button" onclick={() => removeFile(item.path)} class="font-medium text-rose-600 hover:underline">Delete</button>
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
    </div>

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
