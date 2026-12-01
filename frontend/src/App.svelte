<script lang="ts">
  import { api, getToken, setToken } from './lib/api';
  import MetricChart from './lib/components/MetricChart.svelte';
  import SiteDetail from './lib/components/SiteDetail.svelte';
  import AdminArea from './lib/components/AdminArea.svelte';
  import PasswordInput from './lib/components/PasswordInput.svelte';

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
  let services = $state<any[]>([]);
  let metricsRange = $state<'30m' | '3h' | '24h' | '7d' | '30d'>('30m');
  let metrics = $state<any[]>([]);
  let sseSource: EventSource | null = null;

  // Sites & Add Site Wizard
  let sites = $state<any[]>([]);
  let siteSearch = $state('');
  let siteTypeFilter = $state('');
  let quickSearchInput = $state<HTMLInputElement | null>(null);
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

  // Edit Profile Modal
  let showProfileModal = $state(false);
  let profUsername = $state('');
  let profEmail = $state('');
  let profFirst = $state('');
  let profLast = $state('');
  let profTimezone = $state('UTC');
  let profCurrentPassword = $state('');
  let profNewPassword = $state('');
  let savingProfile = $state(false);

  $effect(() => {
    document.documentElement.classList.toggle('dark', dark);
  });

  $effect(() => {
    bootstrap();
    const onKeyDown = (ev: KeyboardEvent) => {
      if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === 'k') {
        ev.preventDefault();
        quickSearchInput?.focus();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => {
      sseSource?.close();
      window.removeEventListener('keydown', onKeyDown);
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
      if (user?.role === 'admin') {
        const inst = await api('/admin/instance');
        services = (inst.services || []).slice(0, 4);
      }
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

  function openProfileModal() {
    if (!user) return;
    profUsername = user.username || '';
    profEmail = user.email || '';
    profFirst = user.first_name || '';
    profLast = user.last_name || '';
    profTimezone = user.timezone || 'UTC';
    profCurrentPassword = '';
    profNewPassword = '';
    showProfileModal = true;
  }

  async function saveProfile(e: Event) {
    e.preventDefault();
    savingProfile = true;
    try {
      const updated = await api('/auth/profile', {
        method: 'PUT',
        body: JSON.stringify({
          username: profUsername,
          email: profEmail,
          first_name: profFirst,
          last_name: profLast,
          timezone: profTimezone,
          current_password: profCurrentPassword || null,
          new_password: profNewPassword || null,
        }),
      });
      user = updated;
      showProfileModal = false;
      profCurrentPassword = '';
      profNewPassword = '';
      notify('Profile updated');
    } catch (err: any) {
      notify(err.message, true);
    } finally {
      savingProfile = false;
    }
  }

  const latestMetric = $derived(metrics[metrics.length - 1] || null);
  const cpuSeries = $derived(metrics.map((m) => Number(m.cpu_percent || 0)));
  const ramSeries = $derived(metrics.map((m) => Number(m.ram_percent || 0)));

  const breadcrumb = $derived.by(() => {
    if (view === 'dashboard') return 'Overview / Server Dashboard';
    if (view === 'sites' && selectedSite) return `Hosting / Sites / ${selectedSite.domain}`;
    if (view === 'sites') return 'Hosting / Sites';
    return 'System / Admin Area';
  });

  function formatUptime(sec: number): string {
    const d = Math.floor(sec / 86400);
    const h = Math.floor((sec % 86400) / 3600);
    const m = Math.floor((sec % 3600) / 60);
    return `${d}d ${h}h ${m}m`;
  }
</script>

<div class="min-h-screen bg-[#F5F7F7] text-slate-900 dark:bg-[#0B1114] dark:text-slate-100">
  {#if toast}
    <div
      role="status"
      class="fixed bottom-4 right-4 z-50 rounded-lg border px-4 py-3 text-sm font-medium text-white shadow-lg {toast.isError
        ? 'border-rose-700 bg-rose-600'
        : 'border-teal-800 bg-teal-700'}"
    >
      {toast.msg}
    </div>
  {/if}

  {#if authChecking}
    <div class="flex min-h-screen items-center justify-center text-sm text-slate-500">Loading NUVRA...</div>
  {:else if !user}
    <main class="flex min-h-screen items-center justify-center p-4">
      <div class="w-full max-w-md rounded-xl border border-[#E2E8E9] bg-white p-7 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
        <div class="flex items-center justify-between">
          <div class="flex items-center gap-2.5">
            <div class="flex h-8 w-8 items-center justify-center rounded-lg bg-teal-700 text-sm font-bold text-white">N</div>
            <div>
              <h1 class="text-xl font-bold tracking-tight text-slate-900 dark:text-white">NUVRA</h1>
              <p class="text-xs text-slate-500 dark:text-slate-400">Calm Cloud Server Console</p>
            </div>
          </div>
          <button
            type="button"
            onclick={() => (dark = !dark)}
            class="rounded-md border border-[#E2E8E9] px-2.5 py-1 text-xs font-medium text-slate-600 hover:bg-slate-50 dark:border-slate-700 dark:text-slate-300 dark:hover:bg-slate-800"
          >
            {dark ? 'Light' : 'Dark'}
          </button>
        </div>

        <form class="mt-6 space-y-4" onsubmit={handleLogin}>
          <div>
            <label for="luser" class="block text-xs font-medium text-slate-700 dark:text-slate-300">Username</label>
            <input
              id="luser"
              type="text"
              required
              bind:value={loginUser}
              placeholder="admin"
              class="mt-1 w-full rounded-lg border border-[#E2E8E9] bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900"
            />
          </div>
          <div>
            <label for="lpass" class="block text-xs font-medium text-slate-700 dark:text-slate-300">Password</label>
            <PasswordInput
              id="lpass"
              required
              bind:value={loginPass}
              class="mt-1 w-full rounded-lg border border-[#E2E8E9] bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900"
            />
          </div>
          {#if requires2fa}
            <div>
              <label for="ltotp" class="block text-xs font-medium text-slate-700 dark:text-slate-300">2FA Authenticator Code</label>
              <input
                id="ltotp"
                type="text"
                required
                bind:value={loginTotp}
                placeholder="123456"
                class="mt-1 w-full rounded-lg border border-[#E2E8E9] bg-white px-3 py-2 font-mono text-sm dark:border-slate-700 dark:bg-slate-900"
              />
            </div>
          {/if}
          <button
            type="submit"
            disabled={loginBusy}
            class="w-full rounded-lg bg-teal-700 px-4 py-2.5 text-sm font-semibold text-white transition hover:bg-teal-800 disabled:opacity-50"
          >
            {loginBusy ? 'Signing in...' : 'Sign in to NUVRA'}
          </button>
        </form>
        <p class="mt-5 text-center text-xs text-slate-500">
          Default first-run credentials: <code class="font-mono">admin</code> / <code class="font-mono">nuvra1234</code>
        </p>
      </div>
    </main>
  {:else}
    <div class="flex min-h-screen">
      <!-- Sidebar -->
      <aside
        class="fixed inset-y-0 left-0 z-40 flex flex-col border-r border-[#E2E8E9] bg-white transition-all dark:border-slate-800 dark:bg-[#11191D] md:static {sidebarCollapsed
          ? 'w-16'
          : 'w-60'} {mobileMenuOpen ? 'translate-x-0' : '-translate-x-full md:translate-x-0'}"
      >
        <div class="flex h-14 items-center justify-between border-b border-[#E2E8E9] px-4 dark:border-slate-800">
          <div class="flex items-center gap-2.5">
            <div class="flex h-7 w-7 shrink-0 items-center justify-center rounded-md bg-teal-700 text-xs font-bold text-white">N</div>
            {#if !sidebarCollapsed}
              <span class="text-base font-bold tracking-tight text-slate-900 dark:text-white">NUVRA</span>
            {/if}
          </div>
          <button
            type="button"
            aria-label="Toggle sidebar"
            aria-expanded={!sidebarCollapsed}
            onclick={() => (sidebarCollapsed = !sidebarCollapsed)}
            class="hidden rounded p-1 text-xs text-slate-400 hover:bg-slate-100 hover:text-slate-700 dark:hover:bg-slate-800 dark:hover:text-slate-200 md:inline-block"
          >
            {sidebarCollapsed ? '>>' : '<<'}
          </button>
          <button type="button" onclick={() => (mobileMenuOpen = false)} class="text-xs text-slate-500 md:hidden">Close</button>
        </div>

        <nav class="flex-1 space-y-5 p-3" aria-label="Primary">
          <div>
            {#if !sidebarCollapsed}
              <div class="px-2.5 pb-1.5 text-[11px] font-semibold uppercase tracking-wider text-slate-400">Overview</div>
            {/if}
            <button
              type="button"
              onclick={() => {
                view = 'dashboard';
                selectedSite = null;
                mobileMenuOpen = false;
              }}
              class="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-left text-sm transition {view === 'dashboard'
                ? 'border border-teal-200/80 bg-teal-50/90 font-semibold text-teal-800 dark:border-teal-800/60 dark:bg-teal-950/60 dark:text-teal-300'
                : 'text-slate-600 hover:bg-slate-100/80 dark:text-slate-300 dark:hover:bg-slate-800/70'}"
            >
              <span>{sidebarCollapsed ? 'D' : 'Dashboard'}</span>
            </button>
          </div>

          <div>
            {#if !sidebarCollapsed}
              <div class="px-2.5 pb-1.5 text-[11px] font-semibold uppercase tracking-wider text-slate-400">Hosting</div>
            {/if}
            <button
              type="button"
              onclick={() => {
                view = 'sites';
                selectedSite = null;
                mobileMenuOpen = false;
              }}
              class="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-left text-sm transition {view === 'sites'
                ? 'border border-teal-200/80 bg-teal-50/90 font-semibold text-teal-800 dark:border-teal-800/60 dark:bg-teal-950/60 dark:text-teal-300'
                : 'text-slate-600 hover:bg-slate-100/80 dark:text-slate-300 dark:hover:bg-slate-800/70'}"
            >
              <span>{sidebarCollapsed ? 'S' : 'Sites'}</span>
            </button>
          </div>

          {#if user.role === 'admin'}
            <div>
              {#if !sidebarCollapsed}
                <div class="px-2.5 pb-1.5 text-[11px] font-semibold uppercase tracking-wider text-slate-400">System</div>
              {/if}
              <button
                type="button"
                onclick={() => {
                  view = 'admin';
                  selectedSite = null;
                  mobileMenuOpen = false;
                }}
                class="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-left text-sm transition {view === 'admin'
                  ? 'border border-teal-200/80 bg-teal-50/90 font-semibold text-teal-800 dark:border-teal-800/60 dark:bg-teal-950/60 dark:text-teal-300'
                  : 'text-slate-600 hover:bg-slate-100/80 dark:text-slate-300 dark:hover:bg-slate-800/70'}"
              >
                <span>{sidebarCollapsed ? 'A' : 'Admin Area'}</span>
              </button>
            </div>
          {/if}
        </nav>
      </aside>

      <!-- Main content -->
      <div class="flex min-w-0 flex-1 flex-col">
        <header class="flex h-14 items-center justify-between gap-4 border-b border-[#E2E8E9] bg-white px-4 dark:border-slate-800 dark:bg-[#11191D] md:px-6">
          <div class="flex items-center gap-3">
            <button type="button" onclick={() => (mobileMenuOpen = true)} class="rounded border border-[#E2E8E9] px-2.5 py-1 text-xs dark:border-slate-700 md:hidden">
              Menu
            </button>
            <span class="text-xs font-medium text-slate-500 dark:text-slate-400">{breadcrumb}</span>
          </div>

          <div class="hidden max-w-sm flex-1 md:block">
            <input
              bind:this={quickSearchInput}
              type="text"
              placeholder="Search sites... (Ctrl+K)"
              bind:value={siteSearch}
              oninput={() => {
                view = 'sites';
                selectedSite = null;
                loadSites();
              }}
              class="w-full rounded-lg border border-[#E2E8E9] bg-[#F5F7F7] px-3 py-1.5 text-xs text-slate-800 placeholder:text-slate-400 focus:border-teal-700 focus:bg-white focus:outline-none dark:border-slate-700 dark:bg-slate-900 dark:text-slate-100"
            />
          </div>

          <div class="flex items-center gap-3 text-xs">
            <button type="button" onclick={openProfileModal} class="font-semibold text-slate-700 hover:text-teal-700 hover:underline dark:text-slate-200 dark:hover:text-teal-400">
              {user.username} ({user.role})
            </button>
            <button type="button" onclick={openProfileModal} class="font-medium text-teal-700 hover:underline dark:text-teal-400">Profile</button>
            <button type="button" onclick={open2faSetup} class="font-medium text-teal-700 hover:underline dark:text-teal-400">2FA</button>
            <button type="button" onclick={() => (dark = !dark)} class="text-slate-600 hover:underline dark:text-slate-300">
              {dark ? 'Light' : 'Dark'}
            </button>
            <button type="button" onclick={handleLogout} class="font-medium text-rose-600 hover:underline">Logout</button>
          </div>
        </header>

        <main class="mx-auto w-full max-w-7xl flex-1 p-4 md:p-6">
          {#if view === 'dashboard'}
            <div class="space-y-5">
              <!-- Server Health Strip -->
              <div class="flex flex-wrap items-center justify-between gap-4 rounded-xl border border-[#E2E8E9] bg-white p-4 dark:border-slate-800 dark:bg-[#11191D]">
                <div class="space-y-1">
                  <div class="flex flex-wrap items-center gap-2.5">
                    <h1 class="text-lg font-bold tracking-tight text-slate-900 dark:text-white">
                      {serverInfo?.hostname || 'Server'}
                    </h1>
                    {#if serverInfo}
                      <span class="rounded-md bg-[#F5F7F7] px-2 py-0.5 font-mono text-xs text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                        {serverInfo.ip_address}
                      </span>
                      <span class="text-xs text-slate-500 dark:text-slate-400">
                        {serverInfo.os_name} · Uptime {formatUptime(serverInfo.uptime_seconds)} · NUVRA v{serverInfo.nuvra_version}
                      </span>
                    {/if}
                  </div>
                  {#if services.length > 0}
                    <div class="flex flex-wrap items-center gap-3 pt-1">
                      {#each services as svc}
                        <span class="inline-flex items-center gap-1.5 text-xs text-slate-600 dark:text-slate-300">
                          <span class="h-1.5 w-1.5 rounded-full {svc.status === 'active' ? 'bg-emerald-500' : 'bg-slate-400'}"></span>
                          {svc.display_name}
                        </span>
                      {/each}
                    </div>
                  {/if}
                </div>

                <div class="flex flex-wrap items-center gap-2">
                  <div class="flex gap-1 rounded-lg border border-[#E2E8E9] bg-[#F5F7F7] p-1 dark:border-slate-800 dark:bg-slate-900">
                    {#each ['30m', '3h', '24h', '7d', '30d'] as r}
                      <button
                        type="button"
                        onclick={() => changeRange(r as any)}
                        class="rounded-md px-2.5 py-1 text-xs font-medium transition {metricsRange === r
                          ? 'bg-white text-teal-800 shadow-2xs dark:bg-slate-800 dark:text-teal-300'
                          : 'text-slate-600 hover:text-slate-900 dark:text-slate-400 dark:hover:text-slate-200'}"
                      >
                        {r}
                      </button>
                    {/each}
                  </div>
                  {#if user.role !== 'user'}
                    <button
                      type="button"
                      onclick={() => (showAddSite = true)}
                      class="rounded-lg bg-teal-700 px-3.5 py-2 text-xs font-semibold text-white transition hover:bg-teal-800"
                    >
                      + Add Site
                    </button>
                  {/if}
                </div>
              </div>

              <!-- Two Wide Telemetry Cards -->
              <div class="grid gap-4 lg:grid-cols-2">
                <MetricChart
                  title="CPU & Load Average"
                  currentValue={latestMetric ? `${latestMetric.cpu_percent.toFixed(1)}%` : '--'}
                  subtitle={latestMetric
                    ? `${serverInfo?.cpu_cores || '-'} cores · Load ${latestMetric.load_1m.toFixed(2)} / ${latestMetric.load_5m.toFixed(2)} / ${latestMetric.load_15m.toFixed(2)}`
                    : ''}
                  points={cpuSeries}
                  strokeColor="#0F766E"
                />
                <MetricChart
                  title="Memory & Disk Utilization"
                  currentValue={latestMetric ? `${latestMetric.ram_percent.toFixed(1)}%` : '--'}
                  subtitle={latestMetric ? `${latestMetric.ram_used_mb} / ${latestMetric.ram_total_mb} MB RAM` : ''}
                  points={ramSeries}
                  strokeColor="#0D9488"
                  progressPercent={latestMetric ? latestMetric.disk_percent : null}
                  progressLabel={latestMetric
                    ? `${latestMetric.disk_used_gb.toFixed(1)} / ${latestMetric.disk_total_gb.toFixed(1)} GB (${latestMetric.disk_percent.toFixed(1)}%)`
                    : ''}
                />
              </div>

              <!-- Hosted Sites Overview Table -->
              <div class="rounded-xl border border-[#E2E8E9] bg-white dark:border-slate-800 dark:bg-[#11191D]">
                <div class="flex items-center justify-between border-b border-[#E2E8E9] px-5 py-3.5 dark:border-slate-800">
                  <h2 class="text-sm font-semibold text-slate-900 dark:text-white">Hosted Sites ({sites.length})</h2>
                  <button
                    type="button"
                    onclick={() => {
                      view = 'sites';
                      selectedSite = null;
                    }}
                    class="text-xs font-medium text-teal-700 hover:underline dark:text-teal-400"
                  >
                    View All Sites
                  </button>
                </div>
                {#if sites.length === 0}
                  <div class="p-8 text-center text-sm text-slate-500">
                    No sites deployed yet. Click <strong class="text-teal-700 dark:text-teal-400">+ Add Site</strong> to deploy WordPress, PHP, Node.js, Python, or Static sites.
                  </div>
                {:else}
                  <div class="overflow-x-auto">
                    <table class="w-full text-left text-sm">
                      <thead>
                        <tr class="border-b border-[#E2E8E9] text-xs text-slate-500 dark:border-slate-800">
                          <th class="px-5 py-2.5 font-medium">Domain</th>
                          <th class="px-5 py-2.5 font-medium">Stack</th>
                          <th class="px-5 py-2.5 font-medium">System User</th>
                          <th class="px-5 py-2.5 text-right font-medium">Action</th>
                        </tr>
                      </thead>
                      <tbody>
                        {#each sites.slice(0, 6) as s}
                          <tr class="border-b border-slate-100 last:border-b-0 dark:border-slate-800/60">
                            <td class="px-5 py-3 font-medium">
                              <button
                                type="button"
                                onclick={() => {
                                  selectedSite = s;
                                  view = 'sites';
                                }}
                                class="text-teal-700 hover:underline dark:text-teal-400"
                              >
                                {s.domain}
                              </button>
                            </td>
                            <td class="px-5 py-3">
                              <span class="rounded-md bg-[#F5F7F7] px-2 py-0.5 text-xs font-medium text-slate-700 dark:bg-slate-800 dark:text-slate-300">
                                {s.site_type} · {s.vhost_template}
                              </span>
                            </td>
                            <td class="px-5 py-3 font-mono text-xs text-slate-600 dark:text-slate-300">{s.site_user}</td>
                            <td class="px-5 py-3 text-right">
                              <button
                                type="button"
                                onclick={() => {
                                  selectedSite = s;
                                  view = 'sites';
                                }}
                                class="text-xs font-medium text-teal-700 hover:underline dark:text-teal-400"
                              >
                                Manage
                              </button>
                            </td>
                          </tr>
                        {/each}
                      </tbody>
                    </table>
                  </div>
                {/if}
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
                    <h1 class="text-2xl font-bold tracking-tight">Sites</h1>
                    <p class="text-sm text-slate-500 dark:text-slate-400">Manage WordPress, PHP, Node.js, Python, Static HTML, and Reverse Proxy sites.</p>
                  </div>
                  {#if user.role !== 'user'}
                    <button
                      type="button"
                      onclick={() => (showAddSite = true)}
                      class="rounded-lg bg-teal-700 px-4 py-2 text-sm font-semibold text-white transition hover:bg-teal-800"
                    >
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
                    class="w-full max-w-xs rounded-lg border border-[#E2E8E9] bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-[#11191D]"
                  />
                  <select
                    bind:value={siteTypeFilter}
                    onchange={loadSites}
                    class="rounded-lg border border-[#E2E8E9] bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-[#11191D]"
                  >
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
                  <div class="rounded-xl border border-dashed border-[#E2E8E9] bg-white p-8 text-center text-sm text-slate-500 dark:border-slate-700 dark:bg-[#11191D]">
                    No sites match your filter. Click "+ Add Site" to deploy your first website.
                  </div>
                {:else}
                  <div class="overflow-x-auto rounded-xl border border-[#E2E8E9] bg-white dark:border-slate-800 dark:bg-[#11191D]">
                    <table class="w-full text-left text-sm">
                      <thead>
                        <tr class="border-b border-[#E2E8E9] text-xs text-slate-500 dark:border-slate-800">
                          <th class="px-4 py-3 font-medium">Domain</th>
                          <th class="px-4 py-3 font-medium">Type</th>
                          <th class="px-4 py-3 font-medium">Template</th>
                          <th class="px-4 py-3 font-medium">Site User</th>
                          <th class="px-4 py-3 text-right font-medium">Actions</th>
                        </tr>
                      </thead>
                      <tbody>
                        {#each sites as s}
                          <tr class="border-b border-slate-100 last:border-b-0 dark:border-slate-800/60">
                            <td class="px-4 py-3 font-semibold">
                              <button type="button" onclick={() => (selectedSite = s)} class="text-teal-700 hover:underline dark:text-teal-400">
                                {s.domain}
                              </button>
                            </td>
                            <td class="px-4 py-3">
                              <span class="rounded-md bg-[#F5F7F7] px-2 py-0.5 text-xs font-medium dark:bg-slate-800">{s.site_type}</span>
                            </td>
                            <td class="px-4 py-3 text-xs text-slate-500">{s.vhost_template}</td>
                            <td class="px-4 py-3 font-mono text-xs">{s.site_user}</td>
                            <td class="px-4 py-3 text-right space-x-3">
                              <button type="button" onclick={() => (selectedSite = s)} class="text-xs font-medium text-teal-700 hover:underline dark:text-teal-400">Manage</button>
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
        <div class="w-full max-w-xl rounded-xl border border-[#E2E8E9] bg-white p-6 shadow-xl dark:border-slate-800 dark:bg-[#11191D]">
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
                class="rounded-lg border px-3 py-2 text-xs font-medium transition {newSiteType === t.id
                  ? 'border-teal-700 bg-teal-50 text-teal-800 dark:bg-teal-950/60 dark:text-teal-300'
                  : 'border-[#E2E8E9] dark:border-slate-700'}"
              >
                {t.label}
              </button>
            {/each}
          </div>

          <form class="mt-4 space-y-3" onsubmit={createSite}>
            <div class="grid gap-3 md:grid-cols-2">
              <div>
                <label for="ndom" class="block text-xs font-medium">Domain Name</label>
                <input id="ndom" type="text" required placeholder="example.com" bind:value={newDomain} class="mt-1 w-full rounded-lg border border-[#E2E8E9] px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900" />
              </div>
              <div>
                <label for="nuser" class="block text-xs font-medium">Site User (Linux)</label>
                <input id="nuser" type="text" required placeholder="siteuser" bind:value={newSiteUser} class="mt-1 w-full rounded-lg border border-[#E2E8E9] px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900" />
              </div>
            </div>
            <div>
              <label for="npw" class="block text-xs font-medium">Site User Password</label>
              <PasswordInput id="npw" bind:value={newSitePass} class="mt-1 w-full rounded-lg border border-[#E2E8E9] px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900" />
            </div>

            {#if newSiteType === 'wordpress'}
              <div class="grid gap-3 md:grid-cols-2">
                <div>
                  <label for="wptitle" class="block text-xs font-medium">WordPress Site Title</label>
                  <input id="wptitle" type="text" bind:value={newWpTitle} placeholder="My Blog" class="mt-1 w-full rounded-lg border border-[#E2E8E9] px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900" />
                </div>
                <div>
                  <label for="wppver" class="block text-xs font-medium">PHP Version</label>
                  <select id="wppver" bind:value={newPhpVersion} class="mt-1 w-full rounded-lg border border-[#E2E8E9] px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900">
                    {#each ['7.4', '8.0', '8.1', '8.2', '8.3', '8.4', '8.5'] as v}
                      <option value={v}>PHP {v}</option>
                    {/each}
                  </select>
                </div>
                <div>
                  <label for="wpadmin" class="block text-xs font-medium">WP Admin Username</label>
                  <input id="wpadmin" type="text" bind:value={newWpAdmin} class="mt-1 w-full rounded-lg border border-[#E2E8E9] px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900" />
                </div>
                <div>
                  <label for="wpadminpw" class="block text-xs font-medium">WP Admin Password</label>
                  <PasswordInput id="wpadminpw" bind:value={newWpAdminPass} class="mt-1 w-full rounded-lg border border-[#E2E8E9] px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900" />
                </div>
                <div class="md:col-span-2">
                  <label for="wpemail" class="block text-xs font-medium">WP Admin Email</label>
                  <input id="wpemail" type="email" bind:value={newWpAdminEmail} placeholder="admin@example.com" class="mt-1 w-full rounded-lg border border-[#E2E8E9] px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900" />
                </div>
              </div>
            {:else if newSiteType === 'php'}
              <div class="grid gap-3 md:grid-cols-2">
                <div>
                  <label for="vtpl" class="block text-xs font-medium">Vhost Template</label>
                  <select id="vtpl" bind:value={newVhostTemplate} class="mt-1 w-full rounded-lg border border-[#E2E8E9] px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900">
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
                  <select id="pver" bind:value={newPhpVersion} class="mt-1 w-full rounded-lg border border-[#E2E8E9] px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900">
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
                  <input id="rver" type="text" bind:value={newRuntimeVersion} class="mt-1 w-full rounded-lg border border-[#E2E8E9] px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900" />
                </div>
                <div>
                  <label for="aport" class="block text-xs font-medium">App Port</label>
                  <input id="aport" type="number" bind:value={newAppPort} class="mt-1 w-full rounded-lg border border-[#E2E8E9] px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900" />
                </div>
              </div>
            {:else if newSiteType === 'reverse_proxy'}
              <div>
                <label for="rpurl" class="block text-xs font-medium">Reverse Proxy Target URL</label>
                <input id="rpurl" type="text" bind:value={newProxyUrl} placeholder="http://127.0.0.1:8080" class="mt-1 w-full rounded-lg border border-[#E2E8E9] px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900" />
              </div>
            {/if}

            <div class="flex justify-end gap-2 pt-2">
              <button type="button" disabled={creatingSite} onclick={() => (showAddSite = false)} class="rounded-lg border border-[#E2E8E9] px-4 py-2 text-sm dark:border-slate-700 disabled:opacity-50">Cancel</button>
              <button type="submit" disabled={creatingSite} class="rounded-lg bg-teal-700 px-4 py-2 text-sm font-semibold text-white transition hover:bg-teal-800 disabled:opacity-50">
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
        <div class="w-full max-w-md rounded-xl border border-[#E2E8E9] bg-white p-6 shadow-xl dark:border-slate-800 dark:bg-[#11191D]">
          <h2 class="text-lg font-bold">Two-Factor Authentication (2FA)</h2>
          {#if user.totp_enabled}
            <p class="mt-2 text-sm text-slate-500">2FA is currently active on your account.</p>
            <div class="mt-4 flex justify-end gap-2">
              <button type="button" onclick={() => (show2faModal = false)} class="rounded-lg border border-[#E2E8E9] px-3 py-1.5 text-sm dark:border-slate-700">Close</button>
              <button type="button" onclick={disable2fa} class="rounded-lg bg-rose-600 px-3 py-1.5 text-sm text-white">Disable 2FA</button>
            </div>
          {:else if totpSetup}
            <p class="mt-2 text-xs text-slate-500">Add this Base32 secret to Google Authenticator / 1Password:</p>
            <code class="mt-2 block break-all rounded-lg bg-[#F5F7F7] p-2.5 font-mono text-xs dark:bg-slate-800">{totpSetup.secret}</code>
            <input type="text" placeholder="Enter 6-digit code" bind:value={totpVerifyCode} class="mt-3 w-full rounded-lg border border-[#E2E8E9] px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900" />
            <div class="mt-4 flex justify-end gap-2">
              <button type="button" onclick={() => (show2faModal = false)} class="rounded-lg border border-[#E2E8E9] px-3 py-1.5 text-sm dark:border-slate-700">Cancel</button>
              <button type="button" onclick={confirmEnable2fa} class="rounded-lg bg-teal-700 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-800">Verify & Enable</button>
            </div>
          {/if}
        </div>
      </div>
    {/if}

    <!-- Edit Profile Modal -->
    {#if showProfileModal}
      <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4" role="dialog" aria-modal="true">
        <div class="w-full max-w-lg rounded-xl border border-[#E2E8E9] bg-white p-6 shadow-xl dark:border-slate-800 dark:bg-[#11191D]">
          <div class="flex items-center justify-between">
            <h2 class="text-lg font-bold">Edit Profile</h2>
            <button type="button" onclick={() => (showProfileModal = false)} class="text-sm text-slate-400 hover:text-slate-600">Close</button>
          </div>
          <form onsubmit={saveProfile} class="mt-4 space-y-3">
            <div class="grid gap-3 md:grid-cols-2">
              <div>
                <label for="prof-username" class="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">Username</label>
                <input id="prof-username" type="text" required bind:value={profUsername} class="w-full rounded-lg border border-[#E2E8E9] px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900" />
              </div>
              <div>
                <label for="prof-email" class="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">Email</label>
                <input id="prof-email" type="email" required bind:value={profEmail} class="w-full rounded-lg border border-[#E2E8E9] px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900" />
              </div>
              <div>
                <label for="prof-first" class="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">First Name</label>
                <input id="prof-first" type="text" bind:value={profFirst} class="w-full rounded-lg border border-[#E2E8E9] px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900" />
              </div>
              <div>
                <label for="prof-last" class="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">Last Name</label>
                <input id="prof-last" type="text" bind:value={profLast} class="w-full rounded-lg border border-[#E2E8E9] px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900" />
              </div>
            </div>
            <div>
              <label for="prof-tz" class="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">Timezone</label>
              <input id="prof-tz" type="text" bind:value={profTimezone} class="w-full rounded-lg border border-[#E2E8E9] px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900" />
            </div>
            <div class="border-t border-[#E2E8E9] pt-3 dark:border-slate-800">
              <p class="mb-2 text-xs font-semibold text-slate-500">Change Password (leave blank to keep current password)</p>
              <div class="grid gap-3 md:grid-cols-2">
                <div>
                  <label for="prof-cur-pw" class="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">Current Password</label>
                  <PasswordInput
                    id="prof-cur-pw"
                    bind:value={profCurrentPassword}
                    ariaLabel="Current Password"
                    class="w-full rounded-lg border border-[#E2E8E9] px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900"
                  />
                </div>
                <div>
                  <label for="prof-new-pw" class="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">New Password</label>
                  <PasswordInput
                    id="prof-new-pw"
                    bind:value={profNewPassword}
                    ariaLabel="New Password"
                    class="w-full rounded-lg border border-[#E2E8E9] px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-900"
                  />
                </div>
              </div>
            </div>
            <div class="flex justify-end gap-2 pt-2">
              <button type="button" onclick={() => (showProfileModal = false)} class="rounded-lg border border-[#E2E8E9] px-4 py-2 text-sm dark:border-slate-700">Cancel</button>
              <button type="submit" disabled={savingProfile} class="rounded-lg bg-teal-700 px-4 py-2 text-sm font-medium text-white hover:bg-teal-800 disabled:opacity-50">
                {savingProfile ? 'Saving...' : 'Save Profile'}
              </button>
            </div>
          </form>
        </div>
      </div>
    {/if}
  {/if}
</div>
