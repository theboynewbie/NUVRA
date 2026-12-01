<script lang="ts">
  import { api, getToken, setToken } from './lib/api';
  import MetricChart from './lib/components/MetricChart.svelte';
  import SiteDetail from './lib/components/SiteDetail.svelte';
  import AdminArea from './lib/components/AdminArea.svelte';

  let user = $state<any>(null);
  let authChecking = $state(true);
  let dark = $state(false);
  let sidebarCollapsed = $state(false);
  let mobileMenuOpen = $state(false);
  let view = $state<'dashboard' | 'sites' | 'admin'>('dashboard');
  let selectedSite = $state<any>(null);

  // Toast
  let toast = $state<{ msg: string; isError: boolean } | null>(null);
  function notify(msg: string, isError = false) {
    toast = { msg, isError };
    setTimeout(() => {
      if (toast?.msg === msg) toast = null;
    }, 4000);
  }

  // Login form
  let loginUser = $state('');
  let loginPass = $state('');
  let loginTotp = $state('');
  let requires2fa = $state(false);
  let loginBusy = $state(false);

  // Dashboard
  let serverInfo = $state<any>(null);
  let metricsRange = $state<'30m' | '3h' | '24h' | '7d' | '30d'>('30m');
  let metrics = $state<any[]>([]);
  let sseSource: EventSource | null = null;

  // Sites & Add Site Wizard
  let sites = $state<any[]>([]);
  let siteSearch = $state('');
  let siteTypeFilter = $state('');
  let showAddSite = $state(false);
  let newSiteType = $state<'wordpress' | 'php' | 'nodejs' | 'static_html' | 'python' | 'reverse_proxy'>('wordpress');
  let newDomain = $state('');
  let newSiteUser = $state('');
  let newSitePass = $state('');
  let newVhostTemplate = $state('laravel');
  let newPhpVersion = $state('8.4');
  let newRuntimeVersion = $state('22');
  let newAppPort = $state(3000);
  let newProxyUrl = $state('http://127.0.0.1:8080');
  let newWpTitle = $state('');
  let newWpAdmin = $state('admin');
  let newWpAdminPass = $state('');
  let newWpAdminEmail = $state('');
  let creatingSite = $state(false);

  // 2FA Modal
  let show2faModal = $state(false);
  let totpSetup = $state<{ secret: string; otpauth_url: string } | null>(null);
  let totpVerifyCode = $state('');

  $effect(() => {
    document.documentElement.classList.toggle('dark', dark);
  });

  $effect(() => {
    bootstrap();
    return () => {
      sseSource?.close();
    };
  });

  async function bootstrap() {
    const token = getToken();
    if (!token) {
      authChecking = false;
      return;
    }
    try {
      const res = await api('/auth/me');
      user = res.user;
      await loadDashboard();
      await loadSites();
      connectSse();
    } catch {
      setToken(null);
      user = null;
    } finally {
      authChecking = false;
    }
  }

  async function handleLogin(e: Event) {
    e.preventDefault();
    loginBusy = true;
    try {
      const res = await api('/auth/login', {
        method: 'POST',
        body: JSON.stringify({
          username: loginUser,
          password: loginPass,
          totp_code: requires2fa ? loginTotp : null,
        }),
      });
      if (res.requires_2fa) {
        requires2fa = true;
        notify('Enter your 6-digit 2FA authenticator code');
        return;
      }
      setToken(res.token);
      user = res.user;
      requires2fa = false;
      loginPass = '';
      loginTotp = '';
      await loadDashboard();
      await loadSites();
      connectSse();
    } catch (err: any) {
      notify(err.message, true);
    } finally {
      loginBusy = false;
    }
  }

  async function handleLogout() {
    try {
      await api('/auth/logout', { method: 'POST' });
    } catch {}
    sseSource?.close();
    setToken(null);
    user = null;
    selectedSite = null;
  }

  async function loadDashboard() {
    try {
      serverInfo = await api('/dashboard/info');
      metrics = await api(`/dashboard/metrics?range=${metricsRange}`);
    } catch (e: any) {
      notify(e.message, true);
    }
  }

  function connectSse() {
    sseSource?.close();
    const token = getToken();
    if (!token) return;
    sseSource = new EventSource(`/api/dashboard/stream?token=${encodeURIComponent(token)}`);
    sseSource.addEventListener('metric', (ev: MessageEvent) => {
      try {
        const pt = JSON.parse(ev.data);
        metrics = [...metrics.slice(-119), pt];
      } catch {}
    });
  }

  async function changeRange(r: '30m' | '3h' | '24h' | '7d' | '30d') {
    metricsRange = r;
    metrics = await api(`/dashboard/metrics?range=${r}`);
  }

  async function loadSites() {
    try {
      const params = new URLSearchParams();
      if (siteSearch) params.set('q', siteSearch);
      if (siteTypeFilter) params.set('site_type', siteTypeFilter);
      sites = await api(`/sites?${params.toString()}`);
    } catch (e: any) {
      notify(e.message, true);
    }
  }

  async function createSite(e: Event) {
    e.preventDefault();
    creatingSite = true;
    try {
      const payload: any = {
        domain: newDomain.trim(),
        site_type: newSiteType,
        site_user: newSiteUser.trim(),
        site_user_password: newSitePass || 'ChangeMe123!',
      };
      if (newSiteType === 'php') {
        payload.vhost_template = newVhostTemplate;
        payload.php_version = newPhpVersion;
      } else if (newSiteType === 'wordpress') {
        payload.php_version = newPhpVersion;
        payload.wp_title = newWpTitle || 'WordPress Site';
        payload.wp_admin_user = newWpAdmin || 'admin';
        payload.wp_admin_password = newWpAdminPass || newSitePass || 'ChangeMe123!';
        payload.wp_admin_email = newWpAdminEmail || `admin@${newDomain.trim()}`;
      } else if (newSiteType === 'nodejs' || newSiteType === 'python') {
        payload.runtime_version = newRuntimeVersion;
        payload.app_port = Number(newAppPort);
      } else if (newSiteType === 'reverse_proxy') {
        payload.proxy_url = newProxyUrl;
      }
      const created = await api('/sites', {
        method: 'POST',
        body: JSON.stringify(payload),
      });
      showAddSite = false;
      newDomain = '';
      newSiteUser = '';
      newSitePass = '';
      newWpAdminPass = '';
      newWpAdminEmail = '';
      await loadSites();
      await loadDashboard();
      selectedSite = created;
      view = 'sites';
      notify(
        created.site_type === 'wordpress'
          ? `WordPress installed for ${created.domain} (DB: wp_${created.site_user.replace(/-/g, '_')})`
          : `Site ${created.domain} created`
      );
    } catch (err: any) {
      notify(err.message, true);
    } finally {
      creatingSite = false;
    }
  }

  async function deleteSite(id: string, domain: string) {
    try {
      await api(`/sites/${id}`, { method: 'DELETE' });
      await loadSites();
      await loadDashboard();
      notify(`Deleted ${domain}`);
    } catch (err: any) {
      notify(err.message, true);
    }
  }

  async function open2faSetup() {
    show2faModal = true;
    if (!user?.totp_enabled) {
      totpSetup = await api('/auth/2fa/setup', { method: 'POST' });
    }
  }

  async function confirmEnable2fa() {
    try {
      await api('/auth/2fa/enable', {
        method: 'POST',
        body: JSON.stringify({ code: totpVerifyCode }),
      });
      user = { ...user, totp_enabled: true };
      show2faModal = false;
      totpVerifyCode = '';
      notify('2FA enabled');
    } catch (e: any) {
      notify(e.message, true);
    }
  }

  async function disable2fa() {
    try {
      await api('/auth/2fa/disable', { method: 'POST' });
      user = { ...user, totp_enabled: false };
      show2faModal = false;
      notify('2FA disabled');
    } catch (e: any) {
      notify(e.message, true);
    }
  }

  const latestMetric = $derived(metrics[metrics.length - 1] || null);
  const cpuSeries = $derived(metrics.map((m) => Number(m.cpu_percent || 0)));
  const ramSeries = $derived(metrics.map((m) => Number(m.ram_percent || 0)));
  const diskSeries = $derived(metrics.map((m) => Number(m.disk_percent || 0)));
  const loadSeries = $derived(metrics.map((m) => Number(m.load_1m || 0)));

  function formatUptime(sec: number): string {
    const d = Math.floor(sec / 86400);
    const h = Math.floor((sec % 86400) / 3600);
    const m = Math.floor((sec % 3600) / 60);
    return `${d}d ${h}h ${m}m`;
  }
</script>

<div class="min-h-screen bg-slate-50 text-slate-900 dark:bg-slate-950 dark:text-slate-100">
  {#if toast}
    <div
      role="status"
      class="fixed right-4 top-4 z-50 rounded-lg px-4 py-3 text-sm font-medium text-white shadow-lg {toast.isError
        ? 'bg-rose-600'
        : 'bg-slate-900 dark:bg-sky-600'}"
    >
      {toast.msg}
    </div>
  {/if}

  {#if authChecking}
    <div class="flex min-h-screen items-center justify-center text-sm text-slate-500">Loading NUVRA...</div>
  {:else if !user}
    <main class="flex min-h-screen items-center justify-center p-4">
      <div class="w-full max-w-md rounded-xl border border-slate-200 bg-white p-6 shadow-sm dark:border-slate-800 dark:bg-slate-900">
        <div class="flex items-center justify-between">
          <div>
            <h1 class="text-2xl font-bold tracking-tight text-slate-900 dark:text-white">NUVRA</h1>
            <p class="text-xs text-slate-500 dark:text-slate-400">Rust + Svelte + NGINX Server Control Panel</p>
          </div>
          <button type="button" onclick={() => (dark = !dark)} class="rounded border border-slate-300 px-2.5 py-1 text-xs dark:border-slate-700">
            {dark ? 'Light' : 'Dark'}
          </button>
        </div>

        <form class="mt-6 space-y-4" onsubmit={handleLogin}>
          <div>
            <label for="luser" class="block text-xs font-medium">Username</label>
            <input id="luser" type="text" required bind:value={loginUser} placeholder="admin" class="mt-1 w-full rounded-md border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          </div>
          <div>
            <label for="lpass" class="block text-xs font-medium">Password</label>
            <input id="lpass" type="password" required bind:value={loginPass} placeholder="••••••••" class="mt-1 w-full rounded-md border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
          </div>
          {#if requires2fa}
            <div>
              <label for="ltotp" class="block text-xs font-medium">2FA Authenticator Code</label>
              <input id="ltotp" type="text" required bind:value={loginTotp} placeholder="123456" class="mt-1 w-full rounded-md border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
            </div>
          {/if}
          <button type="submit" disabled={loginBusy} class="w-full rounded-md bg-sky-600 px-4 py-2 text-sm font-semibold text-white hover:bg-sky-700 disabled:opacity-50">
            {loginBusy ? 'Signing in...' : 'Sign in to NUVRA'}
          </button>
        </form>
        <p class="mt-4 text-center text-xs text-slate-500">
          Default first-run admin credentials: <code>admin</code> / <code>nuvra1234</code>
        </p>
      </div>
    </main>
  {:else}
    <div class="flex min-h-screen">
      <!-- Sidebar -->
      <aside
        class="fixed inset-y-0 left-0 z-40 flex flex-col border-r border-slate-200 bg-white transition-all dark:border-slate-800 dark:bg-slate-900 md:static {sidebarCollapsed
          ? 'w-16'
          : 'w-60'} {mobileMenuOpen ? 'translate-x-0' : '-translate-x-full md:translate-x-0'}"
      >
        <div class="flex h-14 items-center justify-between border-b border-slate-200 px-4 dark:border-slate-800">
          {#if !sidebarCollapsed}
            <span class="text-lg font-bold tracking-tight">NUVRA</span>
          {/if}
          <button
            type="button"
            aria-label="Toggle sidebar"
            aria-expanded={!sidebarCollapsed}
            onclick={() => (sidebarCollapsed = !sidebarCollapsed)}
            class="hidden rounded p-1 text-xs text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800 md:inline-block"
          >
            {sidebarCollapsed ? '>>' : '<<'}
          </button>
          <button type="button" onclick={() => (mobileMenuOpen = false)} class="text-xs md:hidden">Close</button>
        </div>

        <nav class="flex-1 space-y-1 p-2" aria-label="Primary">
          <button
            type="button"
            onclick={() => {
              view = 'dashboard';
              selectedSite = null;
              mobileMenuOpen = false;
            }}
            class="flex w-full items-center gap-2 rounded-md px-3 py-2 text-left text-sm font-medium {view === 'dashboard'
              ? 'bg-sky-600 text-white'
              : 'text-slate-700 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800'}"
          >
            <span>{sidebarCollapsed ? 'D' : 'Dashboard'}</span>
          </button>
          <button
            type="button"
            onclick={() => {
              view = 'sites';
              selectedSite = null;
              mobileMenuOpen = false;
            }}
            class="flex w-full items-center gap-2 rounded-md px-3 py-2 text-left text-sm font-medium {view === 'sites'
              ? 'bg-sky-600 text-white'
              : 'text-slate-700 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800'}"
          >
            <span>{sidebarCollapsed ? 'S' : 'Sites'}</span>
          </button>
          {#if user.role === 'admin'}
            <button
              type="button"
              onclick={() => {
                view = 'admin';
                selectedSite = null;
                mobileMenuOpen = false;
              }}
              class="flex w-full items-center gap-2 rounded-md px-3 py-2 text-left text-sm font-medium {view === 'admin'
                ? 'bg-sky-600 text-white'
                : 'text-slate-700 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800'}"
            >
              <span>{sidebarCollapsed ? 'A' : 'Admin Area'}</span>
            </button>
          {/if}
        </nav>

        <div class="border-t border-slate-200 p-3 text-xs dark:border-slate-800">
          {#if !sidebarCollapsed}
            <div class="font-semibold">{user.username} ({user.role})</div>
            <div class="mt-2 flex flex-wrap gap-2">
              <button type="button" onclick={open2faSetup} class="text-sky-600 hover:underline dark:text-sky-400">2FA</button>
              <button type="button" onclick={() => (dark = !dark)} class="text-slate-600 hover:underline dark:text-slate-300">
                {dark ? 'Light' : 'Dark'}
              </button>
              <button type="button" onclick={handleLogout} class="text-rose-600 hover:underline">Logout</button>
            </div>
          {:else}
            <button type="button" onclick={handleLogout} class="text-rose-600">Out</button>
          {/if}
        </div>
      </aside>

      <!-- Main content -->
      <div class="flex-1 overflow-x-hidden">
        <header class="flex h-14 items-center justify-between border-b border-slate-200 bg-white px-4 dark:border-slate-800 dark:bg-slate-900 md:hidden">
          <button type="button" onclick={() => (mobileMenuOpen = true)} class="rounded border border-slate-300 px-2.5 py-1 text-xs dark:border-slate-700">
            Menu
          </button>
          <span class="font-bold">NUVRA</span>
          <button type="button" onclick={() => (dark = !dark)} class="text-xs">{dark ? 'Light' : 'Dark'}</button>
        </header>

        <main class="mx-auto max-w-7xl p-4 md:p-6">
          {#if view === 'dashboard'}
            <div class="space-y-6">
              <div class="flex flex-wrap items-center justify-between gap-3">
                <div>
                  <h1 class="text-2xl font-bold">Server Dashboard</h1>
                  <p class="text-sm text-slate-500 dark:text-slate-400">Real-time system telemetry streamed from kernel via SSE.</p>
                </div>
                <div class="flex gap-1 rounded-lg border border-slate-200 bg-white p-1 dark:border-slate-800 dark:bg-slate-900">
                  {#each ['30m', '3h', '24h', '7d', '30d'] as r}
                    <button
                      type="button"
                      onclick={() => changeRange(r as any)}
                      class="rounded px-2.5 py-1 text-xs font-medium {metricsRange === r
                        ? 'bg-sky-600 text-white'
                        : 'text-slate-600 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800'}"
                    >
                      {r}
                    </button>
                  {/each}
                </div>
              </div>

              {#if serverInfo}
                <div class="grid gap-3 rounded-lg border border-slate-200 bg-white p-4 text-xs dark:border-slate-800 dark:bg-slate-900 sm:grid-cols-3 lg:grid-cols-6">
                  <div><span class="text-slate-500">Hostname:</span> <strong class="block text-sm">{serverInfo.hostname}</strong></div>
                  <div><span class="text-slate-500">OS:</span> <strong class="block text-sm">{serverInfo.os_name}</strong></div>
                  <div><span class="text-slate-500">IP Address:</span> <strong class="block text-sm font-mono">{serverInfo.ip_address}</strong></div>
                  <div><span class="text-slate-500">NUVRA Version:</span> <strong class="block text-sm">v{serverInfo.nuvra_version}</strong></div>
                  <div><span class="text-slate-500">Uptime:</span> <strong class="block text-sm">{formatUptime(serverInfo.uptime_seconds)}</strong></div>
                  <div><span class="text-slate-500">Active Sites:</span> <strong class="block text-sm">{serverInfo.sites_count}</strong></div>
                </div>
              {/if}

              <div class="grid gap-4 md:grid-cols-2 lg:grid-cols-4">
                <MetricChart
                  title="CPU Usage"
                  currentValue={latestMetric ? `${latestMetric.cpu_percent.toFixed(1)}%` : '--'}
                  subtitle={serverInfo ? `${serverInfo.cpu_cores} CPU cores` : ''}
                  points={cpuSeries}
                  strokeColor="#0284c7"
                />
                <MetricChart
                  title="Memory Usage (RAM)"
                  currentValue={latestMetric ? `${latestMetric.ram_percent.toFixed(1)}%` : '--'}
                  subtitle={latestMetric ? `${latestMetric.ram_used_mb} / ${latestMetric.ram_total_mb} MB` : ''}
                  points={ramSeries}
                  strokeColor="#0d9488"
                />
                <MetricChart
                  title="Disk Usage"
                  currentValue={latestMetric ? `${latestMetric.disk_percent.toFixed(1)}%` : '--'}
                  subtitle={latestMetric ? `${latestMetric.disk_used_gb.toFixed(1)} / ${latestMetric.disk_total_gb.toFixed(1)} GB` : ''}
                  points={diskSeries}
                  strokeColor="#d97706"
                />
                <MetricChart
                  title="Load Average (1m)"
                  currentValue={latestMetric ? latestMetric.load_1m.toFixed(2) : '--'}
                  subtitle={latestMetric ? `5m: ${latestMetric.load_5m.toFixed(2)} | 15m: ${latestMetric.load_15m.toFixed(2)}` : ''}
                  points={loadSeries}
                  max={Math.max(4, ...(loadSeries.length ? loadSeries : [4]))}
                  strokeColor="#7c3aed"
                />
              </div>
            </div>

          {:else if view === 'sites'}
            {#if selectedSite}
              <SiteDetail
                site={selectedSite}
                onBack={() => {
                  selectedSite = null;
                  loadSites();
                }}
                onNotify={notify}
                onSiteUpdated={(u) => (selectedSite = u)}
              />
            {:else}
              <div class="space-y-4">
                <div class="flex flex-wrap items-center justify-between gap-3">
                  <div>
                    <h1 class="text-2xl font-bold">Sites</h1>
                    <p class="text-sm text-slate-500 dark:text-slate-400">Manage WordPress, PHP, Node.js, Python, Static HTML, and Reverse Proxy sites.</p>
                  </div>
                  {#if user.role !== 'user'}
                    <button type="button" onclick={() => (showAddSite = true)} class="rounded-md bg-sky-600 px-4 py-2 text-sm font-medium text-white hover:bg-sky-700">
                      + Add Site
                    </button>
                  {/if}
                </div>

                <div class="flex flex-wrap gap-2">
                  <input
                    type="text"
                    placeholder="Search domain or site user..."
                    bind:value={siteSearch}
                    oninput={loadSites}
                    class="w-full max-w-xs rounded-md border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900"
                  />
                  <select bind:value={siteTypeFilter} onchange={loadSites} class="rounded-md border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900">
                    <option value="">All Types</option>
                    <option value="wordpress">WordPress</option>
                    <option value="php">PHP</option>
                    <option value="nodejs">Node.js</option>
                    <option value="static_html">Static HTML</option>
                    <option value="python">Python</option>
                    <option value="reverse_proxy">Reverse Proxy</option>
                  </select>
                </div>

                {#if sites.length === 0}
                  <div class="rounded-lg border border-dashed border-slate-300 p-8 text-center text-sm text-slate-500 dark:border-slate-700">
                    No sites match your filter. Click "+ Add Site" to deploy your first website.
                  </div>
                {:else}
                  <div class="overflow-x-auto rounded-lg border border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
                    <table class="w-full text-left text-sm">
                      <thead>
                        <tr class="border-b border-slate-200 text-xs text-slate-500 dark:border-slate-800">
                          <th class="p-3">Domain</th>
                          <th class="p-3">Type</th>
                          <th class="p-3">Template</th>
                          <th class="p-3">Site User</th>
                          <th class="p-3 text-right">Actions</th>
                        </tr>
                      </thead>
                      <tbody>
                        {#each sites as s}
                          <tr class="border-b border-slate-100 dark:border-slate-800/60">
                            <td class="p-3 font-semibold">
                              <button type="button" onclick={() => (selectedSite = s)} class="text-sky-600 hover:underline dark:text-sky-400">
                                {s.domain}
                              </button>
                            </td>
                            <td class="p-3"><span class="rounded bg-slate-100 px-2 py-0.5 text-xs dark:bg-slate-800">{s.site_type}</span></td>
                            <td class="p-3 text-xs text-slate-500">{s.vhost_template}</td>
                            <td class="p-3 font-mono text-xs">{s.site_user}</td>
                            <td class="p-3 text-right space-x-3">
                              <button type="button" onclick={() => (selectedSite = s)} class="text-xs font-medium text-sky-600 hover:underline">Manage</button>
                              {#if user.role !== 'user'}
                                <button type="button" onclick={() => deleteSite(s.id, s.domain)} class="text-xs text-rose-600 hover:underline">Delete</button>
                              {/if}
                            </td>
                          </tr>
                        {/each}
                      </tbody>
                    </table>
                  </div>
                {/if}
              </div>
            {/if}

          {:else if view === 'admin'}
            <AdminArea {serverInfo} onNotify={notify} />
          {/if}
        </main>
      </div>
    </div>

    <!-- Add Site Wizard Modal -->
    {#if showAddSite}
      <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4" role="dialog" aria-modal="true">
        <div class="w-full max-w-xl rounded-xl border border-slate-200 bg-white p-6 shadow-xl dark:border-slate-800 dark:bg-slate-900">
          <div class="flex items-center justify-between">
            <h2 class="text-lg font-bold">Add New Site</h2>
            <button type="button" onclick={() => (showAddSite = false)} class="text-sm text-slate-500 hover:underline">Close</button>
          </div>

          <div class="mt-4 grid grid-cols-3 gap-2">
            {#each [
              { id: 'wordpress', label: 'WordPress' },
              { id: 'php', label: 'PHP Site' },
              { id: 'nodejs', label: 'Node.js' },
              { id: 'static_html', label: 'Static HTML' },
              { id: 'python', label: 'Python' },
              { id: 'reverse_proxy', label: 'Reverse Proxy' },
            ] as t}
              <button
                type="button"
                onclick={() => (newSiteType = t.id as any)}
                class="rounded-md border px-3 py-2 text-xs font-medium {newSiteType === t.id
                  ? 'border-sky-600 bg-sky-50 text-sky-700 dark:bg-sky-950 dark:text-sky-300'
                  : 'border-slate-200 dark:border-slate-700'}"
              >
                {t.label}
              </button>
            {/each}
          </div>

          <form class="mt-4 space-y-3" onsubmit={createSite}>
            <div class="grid gap-3 md:grid-cols-2">
              <div>
                <label for="ndom" class="block text-xs font-medium">Domain Name</label>
                <input id="ndom" type="text" required placeholder="example.com" bind:value={newDomain} class="mt-1 w-full rounded border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
              </div>
              <div>
                <label for="nuser" class="block text-xs font-medium">Site User (Linux)</label>
                <input id="nuser" type="text" required placeholder="siteuser" bind:value={newSiteUser} class="mt-1 w-full rounded border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
              </div>
            </div>
            <div>
              <label for="npw" class="block text-xs font-medium">Site User Password</label>
              <input id="npw" type="password" placeholder="StrongPassword123!" bind:value={newSitePass} class="mt-1 w-full rounded border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
            </div>

            {#if newSiteType === 'wordpress'}
              <div class="grid gap-3 md:grid-cols-2">
                <div>
                  <label for="wptitle" class="block text-xs font-medium">WordPress Site Title</label>
                  <input id="wptitle" type="text" bind:value={newWpTitle} placeholder="My Blog" class="mt-1 w-full rounded border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
                </div>
                <div>
                  <label for="wppver" class="block text-xs font-medium">PHP Version</label>
                  <select id="wppver" bind:value={newPhpVersion} class="mt-1 w-full rounded border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800">
                    {#each ['7.4', '8.0', '8.1', '8.2', '8.3', '8.4', '8.5'] as v}
                      <option value={v}>PHP {v}</option>
                    {/each}
                  </select>
                </div>
                <div>
                  <label for="wpadmin" class="block text-xs font-medium">WP Admin Username</label>
                  <input id="wpadmin" type="text" bind:value={newWpAdmin} class="mt-1 w-full rounded border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
                </div>
                <div>
                  <label for="wpadminpw" class="block text-xs font-medium">WP Admin Password</label>
                  <input id="wpadminpw" type="password" bind:value={newWpAdminPass} placeholder="AdminPassword123!" class="mt-1 w-full rounded border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
                </div>
                <div class="md:col-span-2">
                  <label for="wpemail" class="block text-xs font-medium">WP Admin Email</label>
                  <input id="wpemail" type="email" bind:value={newWpAdminEmail} placeholder="admin@example.com" class="mt-1 w-full rounded border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
                </div>
              </div>
            {:else if newSiteType === 'php'}
              <div class="grid gap-3 md:grid-cols-2">
                <div>
                  <label for="vtpl" class="block text-xs font-medium">Vhost Template</label>
                  <select id="vtpl" bind:value={newVhostTemplate} class="mt-1 w-full rounded border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800">
                    <option value="laravel">Laravel</option>
                    <option value="symfony">Symfony</option>
                    <option value="magento">Magento</option>
                    <option value="drupal">Drupal</option>
                    <option value="joomla">Joomla</option>
                    <option value="codeigniter">CodeIgniter</option>
                    <option value="prestashop">PrestaShop</option>
                    <option value="shopware">Shopware</option>
                    <option value="yii">Yii</option>
                    <option value="cakephp">CakePHP</option>
                    <option value="generic_php">Generic PHP</option>
                  </select>
                </div>
                <div>
                  <label for="pver" class="block text-xs font-medium">PHP Version</label>
                  <select id="pver" bind:value={newPhpVersion} class="mt-1 w-full rounded border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800">
                    {#each ['7.4', '8.0', '8.1', '8.2', '8.3', '8.4', '8.5'] as v}
                      <option value={v}>PHP {v}</option>
                    {/each}
                  </select>
                </div>
              </div>
            {:else if newSiteType === 'nodejs' || newSiteType === 'python'}
              <div class="grid gap-3 md:grid-cols-2">
                <div>
                  <label for="rver" class="block text-xs font-medium">{newSiteType === 'nodejs' ? 'Node.js' : 'Python'} Version</label>
                  <input id="rver" type="text" bind:value={newRuntimeVersion} class="mt-1 w-full rounded border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
                </div>
                <div>
                  <label for="aport" class="block text-xs font-medium">App Port</label>
                  <input id="aport" type="number" bind:value={newAppPort} class="mt-1 w-full rounded border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
                </div>
              </div>
            {:else if newSiteType === 'reverse_proxy'}
              <div>
                <label for="rpurl" class="block text-xs font-medium">Reverse Proxy Target URL</label>
                <input id="rpurl" type="text" bind:value={newProxyUrl} placeholder="http://127.0.0.1:8080" class="mt-1 w-full rounded border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
              </div>
            {/if}

            <div class="flex justify-end gap-2 pt-2">
              <button type="button" disabled={creatingSite} onclick={() => (showAddSite = false)} class="rounded border border-slate-300 px-4 py-2 text-sm dark:border-slate-700 disabled:opacity-50">Cancel</button>
              <button type="submit" disabled={creatingSite} class="rounded bg-sky-600 px-4 py-2 text-sm font-medium text-white hover:bg-sky-700 disabled:opacity-50">
                {creatingSite
                  ? newSiteType === 'wordpress'
                    ? 'Downloading & Installing WordPress...'
                    : 'Creating Site...'
                  : 'Create Site'}
              </button>
            </div>
          </form>
        </div>
      </div>
    {/if}

    <!-- 2FA Modal -->
    {#if show2faModal}
      <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4" role="dialog" aria-modal="true">
        <div class="w-full max-w-md rounded-xl border border-slate-200 bg-white p-6 shadow-xl dark:border-slate-800 dark:bg-slate-900">
          <h2 class="text-lg font-bold">Two-Factor Authentication (2FA)</h2>
          {#if user.totp_enabled}
            <p class="mt-2 text-sm text-slate-500">2FA is currently active on your account.</p>
            <div class="mt-4 flex justify-end gap-2">
              <button type="button" onclick={() => (show2faModal = false)} class="rounded border border-slate-300 px-3 py-1.5 text-sm dark:border-slate-700">Close</button>
              <button type="button" onclick={disable2fa} class="rounded bg-rose-600 px-3 py-1.5 text-sm text-white">Disable 2FA</button>
            </div>
          {:else if totpSetup}
            <p class="mt-2 text-xs text-slate-500">Add this Base32 secret to Google Authenticator / 1Password:</p>
            <code class="mt-2 block break-all rounded bg-slate-100 p-2 font-mono text-xs dark:bg-slate-800">{totpSetup.secret}</code>
            <input type="text" placeholder="Enter 6-digit code" bind:value={totpVerifyCode} class="mt-3 w-full rounded border border-slate-300 px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-800" />
            <div class="mt-4 flex justify-end gap-2">
              <button type="button" onclick={() => (show2faModal = false)} class="rounded border border-slate-300 px-3 py-1.5 text-sm dark:border-slate-700">Cancel</button>
              <button type="button" onclick={confirmEnable2fa} class="rounded bg-sky-600 px-3 py-1.5 text-sm text-white">Verify & Enable</button>
            </div>
          {/if}
        </div>
      </div>
    {/if}
  {/if}
</div>
