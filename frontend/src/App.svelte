<script lang="ts">
  import { api, getToken, setToken } from './lib/api';
  import nuvraLogo from './assets/nuvra-logo.webp';
  import nuvraIcon from './assets/nuvra-icon-cropped.png';
  import MetricChart from './lib/components/MetricChart.svelte';
  import SiteDetail from './lib/components/SiteDetail.svelte';
  import AdminArea from './lib/components/AdminArea.svelte';
  import PasswordInput from './lib/components/PasswordInput.svelte';
  import QRCode from 'qrcode';

  let user = $state<any>(null);
  let authChecking = $state(true);
  let dark = $state(false);
  let sidebarCollapsed = $state(false);
  let mobileMenuOpen = $state(false);
  let view = $state<'dashboard' | 'sites' | 'admin'>('dashboard');
  let selectedSite = $state<any>(null);
  let adminSection = $state<string>('users');
  let siteTab = $state<string>('vhost');
  let routeReady = $state(false);

  const ADMIN_SECTIONS = ['users', 'events', 'instance', 'backups', 'security', 'settings', 'cloud'] as const;
  const SITE_TABS = ['vhost', 'settings', 'databases', 'ssl', 'security', 'ssh', 'files', 'crons', 'varnish', 'logs'] as const;

  function buildRouteHash(): string {
    if (view === 'admin' && user?.role === 'admin') {
      const sec = ADMIN_SECTIONS.includes(adminSection as any) ? adminSection : 'users';
      return `#/admin/${sec}`;
    }
    if (view === 'sites') {
      if (selectedSite?.id) {
        const tab = SITE_TABS.includes(siteTab as any) ? siteTab : 'vhost';
        return `#/sites/${encodeURIComponent(selectedSite.id)}/${tab}`;
      }
      return '#/sites';
    }
    return '#/dashboard';
  }

  function applyHashRoute() {
    if (!user) return;
    const raw = (window.location.hash || '').replace(/^#\/?/, '').trim();
    if (!raw || raw === 'dashboard') {
      view = 'dashboard';
      selectedSite = null;
      return;
    }
    const parts = raw.split('/').filter(Boolean).map((p) => {
      try {
        return decodeURIComponent(p);
      } catch {
        return p;
      }
    });
    const head = parts[0];
    if (head === 'admin') {
      if (user.role === 'admin') {
        const sec = parts[1] && ADMIN_SECTIONS.includes(parts[1] as any) ? parts[1] : 'users';
        view = 'admin';
        selectedSite = null;
        adminSection = sec;
      } else {
        view = 'dashboard';
        selectedSite = null;
      }
      return;
    }
    if (head === 'sites') {
      view = 'sites';
      if (parts[1]) {
        const matched = sites.find((s) => s.id === parts[1] || s.domain === parts[1]) || null;
        if (matched) {
          selectedSite = matched;
          siteTab = parts[2] && SITE_TABS.includes(parts[2] as any) ? parts[2] : 'vhost';
        } else {
          selectedSite = null;
        }
      } else {
        selectedSite = null;
      }
      return;
    }
    view = 'dashboard';
    selectedSite = null;
  }

  function openSite(s: any, tab = 'vhost') {
    selectedSite = s;
    siteTab = SITE_TABS.includes(tab as any) ? tab : 'vhost';
    view = 'sites';
  }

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

  // First-Run Setup Wizard
  let needsSetup = $state(false);
  let setupUsername = $state('');
  let setupEmail = $state('');
  let setupFirst = $state('');
  let setupLast = $state('');
  let setupPassword = $state('');
  let setupConfirmPassword = $state('');
  let setupBusy = $state(false);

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
  let newWpMultisite = $state<'single' | 'subdirectory' | 'subdomain'>('single');
  let creatingSite = $state(false);
  let createProgress = $state(0);
  let createStatus = $state('');
  let createError = $state('');

  // 2FA Modal
  let showUserMenu = $state(false);
  let show2faModal = $state(false);
  let totpSetup = $state<{ secret: string; otpauth_url: string } | null>(null);
  let totpQrDataUrl = $state('');
  let copiedTotpSecret = $state(false);
  let totpVerifyCode = $state('');
  let totpInputEl = $state<HTMLInputElement | null>(null);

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
    if (!routeReady || !user) return;
    const targetHash = buildRouteHash();
    if (window.location.hash !== targetHash) {
      window.location.hash = targetHash;
    }
  });

  $effect(() => {
    bootstrap();
    const onHashChange = () => {
      if (routeReady && user) {
        applyHashRoute();
      }
    };
    const onKeyDown = (ev: KeyboardEvent) => {
      if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === 'k') {
        ev.preventDefault();
        quickSearchInput?.focus();
      }
    };
    window.addEventListener('hashchange', onHashChange);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      sseSource?.close();
      window.removeEventListener('hashchange', onHashChange);
      window.removeEventListener('keydown', onKeyDown);
    };
  });

  async function checkSetupStatus() {
    try {
      const st = await api('/auth/setup-status');
      needsSetup = Boolean(st.needs_setup);
    } catch {
      needsSetup = false;
    }
  }

  async function bootstrap() {
    setToken(null);
    try {
      const res = await api('/auth/me');
      user = res.user;
      needsSetup = false;
      if (res.requires_2fa_setup || (user?.role === 'admin' && !user?.totp_enabled)) {
        await open2faSetup();
      } else {
        await loadDashboard();
        await loadSites();
        applyHashRoute();
        routeReady = true;
        connectSse();
      }
    } catch {
      user = null;
      await checkSetupStatus();
    } finally {
      authChecking = false;
    }
  }

  async function handleInitialSetup(e: Event) {
    e.preventDefault();
    if (setupPassword !== setupConfirmPassword) {
      notify('Passwords do not match', true);
      return;
    }
    setupBusy = true;
    try {
      const res = await api('/auth/setup', {
        method: 'POST',
        body: JSON.stringify({
          username: setupUsername,
          email: setupEmail,
          first_name: setupFirst,
          last_name: setupLast,
          password: setupPassword,
          timezone: Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC',
        }),
      });
      setToken(null);
      user = res.user;
      needsSetup = false;
      setupUsername = '';
      setupEmail = '';
      setupFirst = '';
      setupLast = '';
      setupPassword = '';
      setupConfirmPassword = '';
      if (res.requires_2fa_setup || (user?.role === 'admin' && !user?.totp_enabled)) {
        await open2faSetup();
        notify('Administrator account created. Please enable 2FA to continue.');
      } else {
        await loadDashboard();
        await loadSites();
        applyHashRoute();
        routeReady = true;
        connectSse();
        notify('Administrator account created');
      }
    } catch (err: any) {
      notify(err.message, true);
    } finally {
      setupBusy = false;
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
        loginTotp = '';
        notify('Enter your 6-digit 2FA authenticator code');
        queueMicrotask(() => totpInputEl?.focus());
        return;
      }
      setToken(null);
      user = res.user;
      requires2fa = false;
      loginPass = '';
      loginTotp = '';
      if (res.requires_2fa_setup || (user?.role === 'admin' && !user?.totp_enabled)) {
        await open2faSetup();
        notify('2FA is mandatory for Admin accounts. Please complete setup.', true);
      } else {
        await loadDashboard();
        await loadSites();
        applyHashRoute();
        routeReady = true;
        connectSse();
      }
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
    routeReady = false;
    user = null;
    selectedSite = null;
    view = 'dashboard';
    if (window.location.hash) {
      history.replaceState(null, '', window.location.pathname + window.location.search);
    }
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
    if (!user) return;
    sseSource = new EventSource('/api/dashboard/stream');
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
        payload.wp_multisite = newWpMultisite;
      } else if (newSiteType === 'nodejs' || newSiteType === 'python') {
        payload.runtime_version = newRuntimeVersion;
        payload.app_port = Number(newAppPort);
      } else if (newSiteType === 'reverse_proxy') {
        payload.proxy_url = newProxyUrl;
      }
      const jobId = `job_${Date.now()}_${Math.random().toString(36).slice(2, 8)}`;
      payload.job_id = jobId;
      createError = '';
      createProgress = 5;
      createStatus = 'Starting deployment...';
      const pollTimer = setInterval(async () => {
        try {
          const prog = await api(`/sites/progress/${jobId}`);
          if (prog && typeof prog.percent === 'number') {
            createProgress = prog.percent;
            if (prog.message) createStatus = prog.message;
          }
        } catch {
          // ignore transient polling errors
        }
      }, 200);
      try {
        const created = await api('/sites', {
          method: 'POST',
          body: JSON.stringify(payload),
        });
        createProgress = 100;
        createStatus = 'Completed!';
        showAddSite = false;
        newDomain = '';
        newSiteUser = '';
        newSitePass = '';
        newWpAdminPass = '';
        newWpAdminEmail = '';
        newWpMultisite = 'single';
        await loadSites();
        await loadDashboard();
        openSite(created);
        notify(
          created.site_type === 'wordpress'
            ? `WordPress installed for ${created.domain} (DB: wp_${created.site_user.replace(/-/g, '_')})`
            : `Site ${created.domain} created`
        );
      } finally {
        clearInterval(pollTimer);
      }
    } catch (err: any) {
      createError = err?.message || 'Site deployment failed';
      notify(createError, true);
    } finally {
      creatingSite = false;
      createProgress = 0;
      createStatus = '';
    }
  }

  async function toggleSiteStatus(site: any) {
    const next = site.enabled === false;
    try {
      const updated = await api(`/sites/${site.id}/status`, {
        method: 'PUT',
        body: JSON.stringify({ enabled: next }),
      });
      sites = sites.map((s) => (s.id === updated.id ? updated : s));
      if (selectedSite?.id === updated.id) selectedSite = updated;
      notify(`${updated.domain} ${updated.enabled ? 'enabled' : 'disabled'}`);
    } catch (err: any) {
      notify(err.message, true);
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
    copiedTotpSecret = false;
    if (!user?.totp_enabled) {
      totpSetup = await api('/auth/2fa/setup', { method: 'POST' });
      if (totpSetup?.otpauth_url) {
        try {
          totpQrDataUrl = await QRCode.toDataURL(totpSetup.otpauth_url, {
            width: 192,
            margin: 1,
            color: { dark: '#0B1F24', light: '#FFFFFF' },
          });
        } catch {
          totpQrDataUrl = '';
        }
      }
    }
  }

  async function copyTotpSecret() {
    if (!totpSetup?.secret) return;
    try {
      await navigator.clipboard.writeText(totpSetup.secret);
      copiedTotpSecret = true;
      setTimeout(() => (copiedTotpSecret = false), 2000);
    } catch {}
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
      await loadDashboard();
      await loadSites();
      applyHashRoute();
      routeReady = true;
      connectSse();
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
  const netSeries = $derived(metrics.map((m) => Number(m.net_rx_kbps || 0) + Number(m.net_tx_kbps || 0)));
  const netPeakKbps = $derived(Math.max(100, ...netSeries));
  const activeServicesCount = $derived(services.filter((s) => s.status === 'active').length);

  function formatRate(kbps: number): string {
    if (!kbps || kbps < 1) return `${(kbps || 0).toFixed(1)} KB/s`;
    if (kbps < 1024) return `${kbps.toFixed(1)} KB/s`;
    return `${(kbps / 1024).toFixed(2)} MB/s`;
  }

  function formatMb(mb: number): string {
    if (!mb || mb < 1024) return `${(mb || 0).toFixed(1)} MB`;
    return `${(mb / 1024).toFixed(2)} GB`;
  }

  const quickDeployStacks = [
    { type: 'wordpress', name: 'WordPress', desc: 'Managed WP + PHP-FPM + MySQL' },
    { type: 'php', name: 'PHP App', desc: 'Laravel, Symfony, or custom PHP' },
    { type: 'nodejs', name: 'Node.js', desc: 'Express, Next.js, or PM2 daemon' },
    { type: 'python', name: 'Python', desc: 'Django, FastAPI, or Gunicorn' },
    { type: 'static_html', name: 'Static HTML', desc: 'Zero-overhead Nginx static host' },
    { type: 'reverse_proxy', name: 'Reverse Proxy', desc: 'Forward traffic to local ports' },
  ] as const;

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

<svelte:window onclick={(e) => { if (!(e.target as Element)?.closest?.('[data-user-menu]')) showUserMenu = false; }} />

<div class="min-h-screen bg-[#F4F7F8] text-slate-900 dark:bg-[#0A1014] dark:text-slate-100">
  {#if toast}
    <div
      role="status"
      class="fixed bottom-5 right-5 z-[100] rounded-xl border px-5 py-3.5 text-sm font-medium text-white shadow-xl {toast.isError
        ? 'border-rose-700 bg-rose-600'
        : 'border-teal-800 bg-teal-700'}"
    >
      {toast.msg}
    </div>
  {/if}

  {#if authChecking}
    <div class="flex min-h-screen items-center justify-center text-base text-slate-500">Loading NUVRA...</div>
  {:else if !user}
    <main class="flex min-h-screen items-center justify-center p-4">
      <div class="relative w-full {needsSetup ? 'max-w-lg' : 'max-w-md'} rounded-2xl border border-slate-200/80 bg-white p-8 shadow-lg shadow-slate-900/5 dark:border-slate-800 dark:bg-[#11191D]">
        <button
          type="button"
          onclick={() => (dark = !dark)}
          title={dark ? 'Switch to Light Mode' : 'Switch to Dark Mode'}
          aria-label="Toggle theme"
          class="absolute right-5 top-5 flex h-9 w-9 items-center justify-center rounded-xl border border-slate-200/90 bg-slate-50/80 text-slate-600 transition hover:border-teal-500/40 hover:bg-teal-50/60 hover:text-teal-700 dark:border-slate-700/80 dark:bg-slate-900 dark:text-slate-300 dark:hover:border-teal-500/40 dark:hover:bg-slate-800 dark:hover:text-teal-300"
        >
          {#if dark}
            <svg class="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <circle cx="12" cy="12" r="4" />
              <path stroke-linecap="round" d="M12 2v2m0 16v2M4.93 4.93l1.41 1.41m11.32 11.32l1.41 1.41M2 12h2m16 0h2M4.93 19.07l1.41-1.41m11.32-11.32l1.41-1.41" />
            </svg>
          {:else}
            <svg class="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <path stroke-linecap="round" stroke-linejoin="round" d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z" />
            </svg>
          {/if}
        </button>

        <div class="flex flex-col items-center text-center">
          <img src={nuvraIcon} alt="Logo" class="h-20 w-20 object-contain select-none" />
          <p class="mt-3 text-xs font-medium tracking-wide text-slate-500 dark:text-slate-400">
            {needsSetup
              ? 'Initial Administrator Setup'
              : requires2fa
                ? 'Two-Factor Authentication'
                : 'Manage your website with ease'}
          </p>
        </div>

        {#if needsSetup}
          <p class="mt-4 text-sm text-slate-600 dark:text-slate-300">
            Welcome to NUVRA. Create your primary Administrator account to secure this server and open the dashboard.
          </p>
          <form class="mt-5 space-y-4" onsubmit={handleInitialSetup}>
            <div class="grid gap-3 sm:grid-cols-2">
              <div>
                <label for="suser" class="block text-sm font-medium text-slate-700 dark:text-slate-300">Username</label>
                <input
                  id="suser"
                  type="text"
                  required
                  bind:value={setupUsername}
                  class="mt-1.5 w-full rounded-xl border border-slate-200 bg-white px-3.5 py-2.5 text-base dark:border-slate-700 dark:bg-slate-900"
                />
              </div>
              <div>
                <label for="semail" class="block text-sm font-medium text-slate-700 dark:text-slate-300">Email</label>
                <input
                  id="semail"
                  type="email"
                  required
                  bind:value={setupEmail}
                  class="mt-1.5 w-full rounded-xl border border-slate-200 bg-white px-3.5 py-2.5 text-base dark:border-slate-700 dark:bg-slate-900"
                />
              </div>
              <div>
                <label for="sfirst" class="block text-sm font-medium text-slate-700 dark:text-slate-300">First Name</label>
                <input
                  id="sfirst"
                  type="text"
                  bind:value={setupFirst}
                  class="mt-1.5 w-full rounded-xl border border-slate-200 bg-white px-3.5 py-2.5 text-base dark:border-slate-700 dark:bg-slate-900"
                />
              </div>
              <div>
                <label for="slast" class="block text-sm font-medium text-slate-700 dark:text-slate-300">Last Name</label>
                <input
                  id="slast"
                  type="text"
                  bind:value={setupLast}
                  class="mt-1.5 w-full rounded-xl border border-slate-200 bg-white px-3.5 py-2.5 text-base dark:border-slate-700 dark:bg-slate-900"
                />
              </div>
            </div>
            <div>
              <label for="spass" class="block text-sm font-medium text-slate-700 dark:text-slate-300">Password (min. 8 characters)</label>
              <PasswordInput
                id="spass"
                required
                bind:value={setupPassword}
                ariaLabel="Administrator Password"
                class="mt-1.5 w-full rounded-xl border border-slate-200 bg-white px-3.5 py-2.5 text-base dark:border-slate-700 dark:bg-slate-900"
              />
            </div>
            <div>
              <label for="spass2" class="block text-sm font-medium text-slate-700 dark:text-slate-300">Confirm Password</label>
              <PasswordInput
                id="spass2"
                required
                bind:value={setupConfirmPassword}
                ariaLabel="Confirm Administrator Password"
                class="mt-1.5 w-full rounded-xl border border-slate-200 bg-white px-3.5 py-2.5 text-base dark:border-slate-700 dark:bg-slate-900"
              />
            </div>
            <button
              type="submit"
              disabled={setupBusy}
              class="w-full rounded-xl bg-teal-700 px-4 py-3 text-base font-semibold text-white transition hover:bg-teal-800 disabled:opacity-50"
            >
              {setupBusy ? 'Creating account...' : 'Create Admin & Sign In'}
            </button>
          </form>
        {:else if requires2fa}
          <form class="mt-6 space-y-5" onsubmit={handleLogin}>
            <div class="rounded-xl border border-teal-200/80 bg-teal-50/60 p-3.5 text-center dark:border-teal-900/60 dark:bg-teal-950/30">
              <div class="mx-auto mb-2 flex h-10 w-10 items-center justify-center rounded-xl bg-teal-700 text-white shadow-xs">
                <svg class="h-5 w-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z" />
                </svg>
              </div>
              <p class="text-sm font-semibold text-slate-900 dark:text-white">Verifikasi Dua Faktor (2FA)</p>
              <p class="mt-0.5 text-xs text-slate-600 dark:text-slate-300">
                Masukkan 6 digit kode dari aplikasi Authenticator untuk akun <span class="font-mono font-semibold text-teal-700 dark:text-teal-300">{loginUser}</span>.
              </p>
            </div>

            <div>
              <label for="ltotp" class="block text-center text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                Authenticator Code
              </label>
              <input
                bind:this={totpInputEl}
                id="ltotp"
                type="text"
                inputmode="numeric"
                autocomplete="one-time-code"
                maxlength={6}
                required
                bind:value={loginTotp}
                placeholder="000000"
                class="mt-2 w-full rounded-xl border border-slate-200 bg-white px-4 py-3 text-center font-mono text-2xl font-bold tracking-[0.35em] text-slate-900 focus:border-teal-600 focus:outline-none dark:border-slate-700 dark:bg-slate-900 dark:text-white"
              />
            </div>

            <div class="space-y-2.5">
              <button
                type="submit"
                disabled={loginBusy}
                class="w-full rounded-xl bg-teal-700 px-4 py-3 text-base font-semibold text-white transition hover:bg-teal-800 disabled:opacity-50"
              >
                {loginBusy ? 'Verifying...' : 'Verify & Sign In'}
              </button>
              <button
                type="button"
                disabled={loginBusy}
                onclick={() => {
                  requires2fa = false;
                  loginTotp = '';
                }}
                class="w-full rounded-xl border border-slate-200 px-4 py-2.5 text-sm font-medium text-slate-600 transition hover:bg-slate-50 dark:border-slate-700 dark:text-slate-300 dark:hover:bg-slate-800/60"
              >
                ← Back to Login
              </button>
            </div>
          </form>
        {:else}
          <form class="mt-7 space-y-4" onsubmit={handleLogin}>
            <div>
              <label for="luser" class="block text-sm font-medium text-slate-700 dark:text-slate-300">Username</label>
              <input
                id="luser"
                type="text"
                required
                bind:value={loginUser}
                class="mt-1.5 w-full rounded-xl border border-slate-200 bg-white px-3.5 py-2.5 text-base dark:border-slate-700 dark:bg-slate-900"
              />
            </div>
            <div>
              <label for="lpass" class="block text-sm font-medium text-slate-700 dark:text-slate-300">Password</label>
              <PasswordInput
                id="lpass"
                required
                bind:value={loginPass}
                class="mt-1.5 w-full rounded-xl border border-slate-200 bg-white px-3.5 py-2.5 text-base dark:border-slate-700 dark:bg-slate-900"
              />
            </div>
            <button
              type="submit"
              disabled={loginBusy}
              class="w-full rounded-xl bg-teal-700 px-4 py-3 text-base font-semibold text-white transition hover:bg-teal-800 disabled:opacity-50"
            >
              {loginBusy ? 'Signing in...' : 'Sign in to NUVRA'}
            </button>
          </form>
        {/if}
      </div>
    </main>
  {:else}
    <div class="flex min-h-screen">
      <!-- Obsidian Sidebar -->
      <aside
        class="fixed inset-y-0 left-0 z-40 flex flex-col border-r border-slate-800/80 bg-[#0C1418] text-slate-200 transition-all md:static {sidebarCollapsed
          ? 'w-20'
          : 'w-64'} {mobileMenuOpen ? 'translate-x-0' : '-translate-x-full md:translate-x-0'}"
      >
        <div class="flex h-16 items-center justify-between border-b border-slate-800/80 px-4">
          <div class="flex items-center gap-3 overflow-hidden">
            {#if sidebarCollapsed}
              <img src={nuvraIcon} alt="NUVRA" class="h-9 w-9 shrink-0 object-contain select-none" />
            {:else}
              <img src={nuvraLogo} alt="NUVRA" class="h-11 w-40 shrink-0 object-cover object-center select-none" />
            {/if}
          </div>
          <button
            type="button"
            aria-label="Toggle sidebar"
            aria-expanded={!sidebarCollapsed}
            onclick={() => (sidebarCollapsed = !sidebarCollapsed)}
            class="hidden rounded-lg p-1.5 text-slate-400 transition hover:bg-slate-800 hover:text-white md:inline-flex"
          >
            <svg class="h-4 w-4 transition-transform {sidebarCollapsed ? 'rotate-180' : ''}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <path stroke-linecap="round" stroke-linejoin="round" d="M15 19l-7-7 7-7" />
            </svg>
          </button>
          <button type="button" onclick={() => (mobileMenuOpen = false)} class="text-sm text-slate-400 hover:text-white md:hidden">Close</button>
        </div>

        <nav class="flex-1 space-y-6 p-3.5" aria-label="Primary">
          <div>
            {#if !sidebarCollapsed}
              <div class="px-3 pb-2 text-xs font-semibold uppercase tracking-widest text-slate-500">Overview</div>
            {/if}
            <button
              type="button"
              onclick={() => {
                view = 'dashboard';
                selectedSite = null;
                mobileMenuOpen = false;
              }}
              class="flex w-full items-center gap-3 rounded-xl px-3.5 py-2.5 text-left text-[15px] font-medium transition {view === 'dashboard'
                ? 'bg-teal-500/15 text-teal-300 ring-1 ring-teal-500/30'
                : 'text-slate-300 hover:bg-slate-800/70 hover:text-white'}"
            >
              <svg class="h-5 w-5 shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                <rect x="3" y="3" width="7" height="9" rx="1.5" />
                <rect x="14" y="3" width="7" height="5" rx="1.5" />
                <rect x="14" y="12" width="7" height="9" rx="1.5" />
                <rect x="3" y="16" width="7" height="5" rx="1.5" />
              </svg>
              {#if !sidebarCollapsed}
                <span>Dashboard</span>
              {/if}
            </button>
          </div>

          <div>
            {#if !sidebarCollapsed}
              <div class="px-3 pb-2 text-xs font-semibold uppercase tracking-widest text-slate-500">Hosting</div>
            {/if}
            <button
              type="button"
              onclick={() => {
                view = 'sites';
                selectedSite = null;
                mobileMenuOpen = false;
              }}
              class="flex w-full items-center gap-3 rounded-xl px-3.5 py-2.5 text-left text-[15px] font-medium transition {view === 'sites'
                ? 'bg-teal-500/15 text-teal-300 ring-1 ring-teal-500/30'
                : 'text-slate-300 hover:bg-slate-800/70 hover:text-white'}"
            >
              <svg class="h-5 w-5 shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                <circle cx="12" cy="12" r="9" />
                <path d="M3.6 9h16.8M3.6 15h16.8M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18" />
              </svg>
              {#if !sidebarCollapsed}
                <span>Sites</span>
              {/if}
            </button>
          </div>

          {#if user.role === 'admin'}
            <div>
              {#if !sidebarCollapsed}
                <div class="px-3 pb-2 text-xs font-semibold uppercase tracking-widest text-slate-500">System</div>
              {/if}
              <button
                type="button"
                onclick={() => {
                  view = 'admin';
                  selectedSite = null;
                  mobileMenuOpen = false;
                }}
                class="flex w-full items-center gap-3 rounded-xl px-3.5 py-2.5 text-left text-[15px] font-medium transition {view === 'admin'
                  ? 'bg-teal-500/15 text-teal-300 ring-1 ring-teal-500/30'
                  : 'text-slate-300 hover:bg-slate-800/70 hover:text-white'}"
              >
                <svg class="h-5 w-5 shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M12 3l7 4v5c0 5-3.5 8-7 9-3.5-1-7-4-7-9V7l7-4z" />
                </svg>
                {#if !sidebarCollapsed}
                  <span>Admin Area</span>
                {/if}
              </button>
            </div>
          {/if}
        </nav>

        {#if !sidebarCollapsed && serverInfo}
          <div class="m-3.5 rounded-xl border border-slate-800 bg-slate-900/70 p-3.5">
            <div class="flex items-center justify-between">
              <span class="text-sm font-semibold text-white">{serverInfo.hostname}</span>
              <span class="inline-flex items-center gap-1.5 text-xs font-medium text-emerald-400">
                <span class="h-2 w-2 rounded-full bg-emerald-400"></span>
                Online
              </span>
            </div>
            <div class="mt-1 font-mono text-xs text-slate-400">{serverInfo.ip_address}</div>
          </div>
        {/if}
      </aside>

      <!-- Main content -->
      <div class="flex min-w-0 flex-1 flex-col">
        <header class="sticky top-0 z-30 flex h-16 items-center justify-between gap-4 border-b border-slate-200/80 bg-white/85 px-5 backdrop-blur-md dark:border-slate-800 dark:bg-[#0E161A]/85 md:px-8">
          <div class="flex items-center gap-3">
            <button type="button" onclick={() => (mobileMenuOpen = true)} class="rounded-lg border border-slate-200 px-3 py-1.5 text-sm font-medium dark:border-slate-700 md:hidden">
              Menu
            </button>
            <span class="text-sm font-semibold text-slate-700 dark:text-slate-200">{breadcrumb}</span>
          </div>

          <div class="hidden max-w-md flex-1 md:block">
            <div class="relative flex items-center">
              <svg class="pointer-events-none absolute left-3.5 h-4 w-4 text-slate-400" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <circle cx="11" cy="11" r="7" />
                <path stroke-linecap="round" d="M20 20l-3.5-3.5" />
              </svg>
              <input
                bind:this={quickSearchInput}
                type="text"
                placeholder="Search sites..."
                bind:value={siteSearch}
                oninput={() => {
                  view = 'sites';
                  selectedSite = null;
                  loadSites();
                }}
                class="h-10 w-full rounded-xl border border-slate-200 bg-slate-100/80 pl-10 pr-16 text-sm text-slate-800 placeholder:text-slate-400 focus:border-teal-600 focus:bg-white focus:outline-none dark:border-slate-700 dark:bg-slate-900 dark:text-slate-100"
              />
              <kbd class="pointer-events-none absolute right-2.5 rounded-md border border-slate-200 bg-white px-1.5 py-0.5 font-mono text-[11px] text-slate-400 dark:border-slate-700 dark:bg-slate-800">
                Ctrl+K
              </kbd>
            </div>
          </div>

          <div class="flex items-center gap-2.5 text-sm">
            <!-- Theme Toggle Pill -->
            <button
              type="button"
              onclick={() => (dark = !dark)}
              title={dark ? 'Switch to Light Mode' : 'Switch to Dark Mode'}
              aria-label="Toggle theme"
              class="flex h-10 w-10 items-center justify-center rounded-xl border border-slate-200/90 bg-white text-slate-600 shadow-xs transition hover:border-teal-500/40 hover:bg-teal-50/50 hover:text-teal-700 dark:border-slate-700/80 dark:bg-slate-900 dark:text-slate-300 dark:hover:border-teal-500/40 dark:hover:bg-slate-800 dark:hover:text-teal-300"
            >
              {#if dark}
                <svg class="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                  <circle cx="12" cy="12" r="4" />
                  <path stroke-linecap="round" d="M12 2v2m0 16v2M4.93 4.93l1.41 1.41m11.32 11.32l1.41 1.41M2 12h2m16 0h2M4.93 19.07l1.41-1.41m11.32-11.32l1.41-1.41" />
                </svg>
              {:else}
                <svg class="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z" />
                </svg>
              {/if}
            </button>

            <!-- User Account Dropdown -->
            <div class="relative">
              <button
                type="button"
                onclick={(e) => { e.stopPropagation(); showUserMenu = !showUserMenu; }}
                class={`flex h-10 items-center gap-2.5 rounded-xl border px-2.5 pr-3 transition shadow-xs ${
                  showUserMenu
                    ? 'border-teal-600/50 bg-teal-50/60 dark:border-teal-500/50 dark:bg-teal-950/40'
                    : 'border-slate-200/90 bg-white hover:border-teal-500/40 hover:bg-slate-50/80 dark:border-slate-700/80 dark:bg-slate-900 dark:hover:bg-slate-800'
                }`}
              >
                <div class="relative flex h-7 w-7 items-center justify-center rounded-lg bg-gradient-to-br from-teal-500 via-teal-600 to-emerald-700 text-xs font-bold text-white uppercase shadow-xs">
                  {user.username.slice(0, 1)}
                  <span class="absolute -bottom-0.5 -right-0.5 h-2.5 w-2.5 rounded-full border-2 border-white bg-emerald-400 dark:border-slate-900"></span>
                </div>
                <div class="hidden text-left leading-tight sm:block">
                  <div class="flex items-center gap-1.5">
                    <span class="text-xs font-semibold text-slate-800 dark:text-slate-100">{user.username}</span>
                    <span class="rounded-md bg-teal-500/10 px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide text-teal-700 dark:bg-teal-400/15 dark:text-teal-300">{user.role}</span>
                  </div>
                </div>
                <svg class={`h-4 w-4 text-slate-400 transition-transform ${showUserMenu ? 'rotate-180 text-teal-600' : ''}`} viewBox="0 0 20 20" fill="currentColor">
                  <path fill-rule="evenodd" d="M5.23 7.21a.75.75 0 011.06.02L10 11.168l3.71-3.938a.75.75 0 111.08 1.04l-4.25 4.5a.75.75 0 01-1.08 0l-4.25-4.5a.75.75 0 01.02-1.06z" clip-rule="evenodd" />
                </svg>
              </button>

              {#if showUserMenu}
                <div
                  data-user-menu
                  class="absolute right-0 z-50 mt-2 w-64 overflow-hidden rounded-2xl border border-slate-200/90 bg-white/95 p-1.5 shadow-2xl backdrop-blur-md dark:border-slate-700/80 dark:bg-[#11191D]/95"
                >
                  <!-- Account Header -->
                  <div class="mb-1 flex items-center gap-3 rounded-xl bg-gradient-to-br from-[#0B1F24] via-[#0F2D33] to-[#114247] p-3 text-white">
                    <div class="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg bg-white/15 text-sm font-bold uppercase backdrop-blur-xs">
                      {user.username.slice(0, 1)}
                    </div>
                    <div class="min-w-0 flex-1">
                      <div class="truncate text-sm font-semibold">{user.username}</div>
                      <div class="flex items-center gap-1.5 text-[11px] text-teal-200">
                        <span class="h-1.5 w-1.5 rounded-full bg-emerald-400"></span>
                        <span class="uppercase tracking-wider">{user.role}</span>
                      </div>
                    </div>
                  </div>

                  <!-- Menu Items -->
                  <button
                    type="button"
                    onclick={() => { showUserMenu = false; openProfileModal(); }}
                    class="flex w-full items-center gap-3 rounded-xl px-3 py-2.5 text-left text-sm font-medium text-slate-700 transition hover:bg-teal-50 hover:text-teal-800 dark:text-slate-200 dark:hover:bg-slate-800/80 dark:hover:text-teal-300"
                  >
                    <svg class="h-4 w-4 text-slate-400" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                      <path stroke-linecap="round" stroke-linejoin="round" d="M20 21v-2a4 4 0 0 0-4-4H8a4 4 0 0 0-4 4v2" />
                      <circle cx="12" cy="7" r="4" />
                    </svg>
                    <span>Profile & Password</span>
                  </button>

                  <button
                    type="button"
                    onclick={() => { showUserMenu = false; open2faSetup(); }}
                    class="flex w-full items-center justify-between rounded-xl px-3 py-2.5 text-left text-sm font-medium text-slate-700 transition hover:bg-teal-50 hover:text-teal-800 dark:text-slate-200 dark:hover:bg-slate-800/80 dark:hover:text-teal-300"
                  >
                    <span class="flex items-center gap-3">
                      <svg class="h-4 w-4 text-slate-400" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                        <path stroke-linecap="round" stroke-linejoin="round" d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z" />
                      </svg>
                      <span>Two-Factor Auth (2FA)</span>
                    </span>
                    <span class={`rounded-md px-1.5 py-0.5 text-[10px] font-semibold ${user.totp_enabled ? 'bg-emerald-500/15 text-emerald-700 dark:text-emerald-400' : 'bg-slate-100 text-slate-500 dark:bg-slate-800 dark:text-slate-400'}`}>
                      {user.totp_enabled ? 'ON' : 'OFF'}
                    </span>
                  </button>

                  <button
                    type="button"
                    onclick={() => { dark = !dark; }}
                    class="flex w-full items-center justify-between rounded-xl px-3 py-2.5 text-left text-sm font-medium text-slate-700 transition hover:bg-teal-50 hover:text-teal-800 dark:text-slate-200 dark:hover:bg-slate-800/80 dark:hover:text-teal-300"
                  >
                    <span class="flex items-center gap-3">
                      <svg class="h-4 w-4 text-slate-400" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                        <path stroke-linecap="round" stroke-linejoin="round" d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z" />
                      </svg>
                      <span>Appearance</span>
                    </span>
                    <span class="rounded-md bg-slate-100 px-1.5 py-0.5 text-[10px] font-semibold text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                      {dark ? 'Dark' : 'Light'}
                    </span>
                  </button>

                  <div class="my-1 border-t border-slate-100 dark:border-slate-800"></div>

                  <button
                    type="button"
                    onclick={() => { showUserMenu = false; handleLogout(); }}
                    class="flex w-full items-center gap-3 rounded-xl px-3 py-2.5 text-left text-sm font-semibold text-rose-600 transition hover:bg-rose-50 dark:text-rose-400 dark:hover:bg-rose-950/40"
                  >
                    <svg class="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                      <path stroke-linecap="round" stroke-linejoin="round" d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4M16 17l5-5-5-5M21 12H9" />
                    </svg>
                    <span>Logout</span>
                  </button>
                </div>
              {/if}
            </div>
          </div>
        </header>

        <main class="mx-auto w-full max-w-[1440px] flex-1 p-5 md:p-7 lg:p-8">
          {#if view === 'dashboard'}
            <div class="space-y-6">
              <!-- Luxury Hero Server Banner -->
              <div class="rounded-2xl bg-gradient-to-br from-[#0B1F24] via-[#0F2D33] to-[#114247] p-6 text-white shadow-lg shadow-slate-900/10 lg:p-7">
                <div class="flex flex-wrap items-start justify-between gap-5">
                  <div class="space-y-2">
                    <div class="inline-flex items-center gap-2 text-xs font-semibold uppercase tracking-widest text-teal-300">
                      <span class="h-2 w-2 animate-pulse rounded-full bg-emerald-400"></span>
                      Server Online
                    </div>
                    <div class="flex flex-wrap items-center gap-3">
                      <h1 class="text-2xl font-bold tracking-tight text-white lg:text-3xl">
                        {serverInfo?.hostname || 'Server'}
                      </h1>
                      {#if serverInfo}
                        <span class="rounded-lg bg-white/10 px-3 py-1 font-mono text-sm font-medium text-teal-100 ring-1 ring-white/15">
                          {serverInfo.ip_address}
                        </span>
                      {/if}
                    </div>
                    {#if serverInfo}
                      <p class="text-sm text-slate-300">
                        {serverInfo.os_name} · Uptime {formatUptime(serverInfo.uptime_seconds)} · NUVRA v{serverInfo.nuvra_version}
                      </p>
                    {/if}
                  </div>

                  <div class="flex flex-wrap items-center gap-3">
                    <div class="flex gap-1 rounded-xl bg-white/10 p-1 ring-1 ring-white/15">
                      {#each ['30m', '3h', '24h', '7d', '30d'] as r}
                        <button
                          type="button"
                          onclick={() => changeRange(r as any)}
                          class="rounded-lg px-3 py-1.5 text-sm font-medium transition {metricsRange === r
                            ? 'bg-white text-slate-900 shadow-xs'
                            : 'text-slate-200 hover:bg-white/10 hover:text-white'}"
                        >
                          {r}
                        </button>
                      {/each}
                    </div>
                    {#if user.role !== 'user'}
                      <button
                        type="button"
                        onclick={() => (showAddSite = true)}
                        class="rounded-xl bg-teal-400 px-4 py-2.5 text-sm font-bold text-slate-950 shadow-md transition hover:bg-teal-300"
                      >
                        + Add Site
                      </button>
                    {/if}
                  </div>
                </div>

                {#if services.length > 0}
                  <div class="mt-5 flex flex-wrap items-center gap-2.5 border-t border-white/10 pt-4">
                    {#each services as svc}
                      <span class="inline-flex items-center gap-2 rounded-lg bg-white/10 px-3 py-1.5 text-sm text-slate-100">
                        <span class="h-2 w-2 rounded-full {svc.status === 'active' ? 'bg-emerald-400' : 'bg-slate-400'}"></span>
                        {svc.display_name}
                      </span>
                    {/each}
                  </div>
                {/if}
              </div>

              <!-- 4-Column KPI Stat Cards -->
              <div class="grid gap-5 sm:grid-cols-2 xl:grid-cols-4">
                <div class="rounded-2xl border border-slate-200/80 bg-white p-5 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
                  <div class="flex items-center justify-between">
                    <span class="text-sm font-medium text-slate-500 dark:text-slate-400">CPU Load</span>
                    <span class="flex h-9 w-9 items-center justify-center rounded-xl bg-teal-50 text-teal-700 dark:bg-teal-950/60 dark:text-teal-400">
                      <svg class="h-5 w-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                        <rect x="6" y="6" width="12" height="12" rx="2" />
                        <path d="M9 2v4M15 2v4M9 18v4M15 18v4M2 9h4M2 15h4M18 9h4M18 15h4" />
                      </svg>
                    </span>
                  </div>
                  <div class="mt-3 font-mono text-3xl font-bold tabular-nums tracking-tight text-slate-900 dark:text-white">
                    {latestMetric ? `${latestMetric.cpu_percent.toFixed(1)}%` : '--'}
                  </div>
                  <p class="mt-1 text-sm text-slate-500 dark:text-slate-400">
                    {latestMetric ? `${serverInfo?.cpu_cores || '-'} cores · Load ${latestMetric.load_1m.toFixed(2)}` : 'Collecting metrics...'}
                  </p>
                  <div class="mt-3 h-1.5 w-full overflow-hidden rounded-full bg-slate-100 dark:bg-slate-800">
                    <div class="h-full rounded-full bg-teal-600 transition-all" style={`width: ${Math.max(2, Math.min(100, latestMetric?.cpu_percent || 0)).toFixed(1)}%`}></div>
                  </div>
                </div>

                <div class="rounded-2xl border border-slate-200/80 bg-white p-5 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
                  <div class="flex items-center justify-between">
                    <span class="text-sm font-medium text-slate-500 dark:text-slate-400">Memory Usage</span>
                    <span class="flex h-9 w-9 items-center justify-center rounded-xl bg-cyan-50 text-cyan-700 dark:bg-cyan-950/60 dark:text-cyan-400">
                      <svg class="h-5 w-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                        <rect x="3" y="7" width="18" height="10" rx="2" />
                        <path d="M7 11v2M11 11v2M15 11v2M19 11v2" />
                      </svg>
                    </span>
                  </div>
                  <div class="mt-3 font-mono text-3xl font-bold tabular-nums tracking-tight text-slate-900 dark:text-white">
                    {latestMetric ? `${latestMetric.ram_percent.toFixed(1)}%` : '--'}
                  </div>
                  <p class="mt-1 text-sm text-slate-500 dark:text-slate-400">
                    {latestMetric ? `${latestMetric.ram_used_mb} / ${latestMetric.ram_total_mb} MB RAM` : 'Collecting metrics...'}
                  </p>
                  <div class="mt-3 h-1.5 w-full overflow-hidden rounded-full bg-slate-100 dark:bg-slate-800">
                    <div class="h-full rounded-full bg-cyan-600 transition-all" style={`width: ${Math.max(2, Math.min(100, latestMetric?.ram_percent || 0)).toFixed(1)}%`}></div>
                  </div>
                </div>

                <div class="rounded-2xl border border-slate-200/80 bg-white p-5 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
                  <div class="flex items-center justify-between">
                    <span class="text-sm font-medium text-slate-500 dark:text-slate-400">Disk Storage</span>
                    <span class="flex h-9 w-9 items-center justify-center rounded-xl bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-400">
                      <svg class="h-5 w-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                        <ellipse cx="12" cy="6" rx="8" ry="3" />
                        <path d="M4 6v6c0 1.66 3.58 3 8 3s8-1.34 8-3V6M4 12v6c0 1.66 3.58 3 8 3s8-1.34 8-3v-6" />
                      </svg>
                    </span>
                  </div>
                  <div class="mt-3 font-mono text-3xl font-bold tabular-nums tracking-tight text-slate-900 dark:text-white">
                    {latestMetric ? `${latestMetric.disk_percent.toFixed(1)}%` : '--'}
                  </div>
                  <p class="mt-1 text-sm text-slate-500 dark:text-slate-400">
                    {latestMetric ? `${latestMetric.disk_used_gb.toFixed(1)} / ${latestMetric.disk_total_gb.toFixed(1)} GB used` : 'Collecting metrics...'}
                  </p>
                  <div class="mt-3 h-1.5 w-full overflow-hidden rounded-full bg-slate-100 dark:bg-slate-800">
                    <div class="h-full rounded-full bg-emerald-600 transition-all" style={`width: ${Math.max(2, Math.min(100, latestMetric?.disk_percent || 0)).toFixed(1)}%`}></div>
                  </div>
                </div>

                <div class="rounded-2xl border border-slate-200/80 bg-white p-5 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
                  <div class="flex items-center justify-between">
                    <span class="text-sm font-medium text-slate-500 dark:text-slate-400">Network I/O</span>
                    <span class="flex h-9 w-9 items-center justify-center rounded-xl bg-indigo-50 text-indigo-700 dark:bg-indigo-950/60 dark:text-indigo-400">
                      <svg class="h-5 w-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                        <path stroke-linecap="round" stroke-linejoin="round" d="M7 16V4m0 0L3 8m4-4l4 4M17 8v12m0 0l4-4m-4 4l-4-4" />
                      </svg>
                    </span>
                  </div>
                  <div class="mt-3 font-mono text-2xl font-bold tabular-nums tracking-tight text-slate-900 dark:text-white">
                    {latestMetric ? formatRate((latestMetric.net_rx_kbps || 0) + (latestMetric.net_tx_kbps || 0)) : '--'}
                  </div>
                  <p class="mt-1 font-mono text-xs text-slate-500 dark:text-slate-400">
                    {latestMetric ? `↓ ${formatRate(latestMetric.net_rx_kbps || 0)} · ↑ ${formatRate(latestMetric.net_tx_kbps || 0)}` : 'Collecting metrics...'}
                  </p>
                  <div class="mt-3 text-xs font-medium text-slate-500 dark:text-slate-400">
                    {(latestMetric?.net_interfaces || []).length > 0
                      ? `Primary NIC: ${latestMetric.net_interfaces[0].name}${
                          latestMetric.net_interfaces[0].link_speed_mbps
                            ? ` (${
                                latestMetric.net_interfaces[0].link_speed_mbps >= 1000
                                  ? `${
                                      latestMetric.net_interfaces[0].link_speed_mbps % 1000 === 0
                                        ? latestMetric.net_interfaces[0].link_speed_mbps / 1000
                                        : (latestMetric.net_interfaces[0].link_speed_mbps / 1000).toFixed(1)
                                    } Gbps`
                                  : `${latestMetric.net_interfaces[0].link_speed_mbps} Mbps`
                              })`
                            : ''
                        }`
                      : `${activeServicesCount}/${services.length} services running`}
                  </div>
                </div>
              </div>

              <!-- Two Wide Telemetry Charts (No Duplicate Disk Bar) -->
              <div class="grid gap-6 lg:grid-cols-2">
                <MetricChart
                  title="CPU Utilization History"
                  currentValue={latestMetric ? `${latestMetric.cpu_percent.toFixed(1)}%` : '--'}
                  subtitle={latestMetric
                    ? `Load avg ${latestMetric.load_1m.toFixed(2)} / ${latestMetric.load_5m.toFixed(2)} / ${latestMetric.load_15m.toFixed(2)}`
                    : ''}
                  points={cpuSeries}
                  strokeColor="#0F766E"
                />
                <MetricChart
                  title="Memory Utilization History"
                  currentValue={latestMetric ? `${latestMetric.ram_percent.toFixed(1)}%` : '--'}
                  subtitle={latestMetric ? `${latestMetric.ram_used_mb} / ${latestMetric.ram_total_mb} MB RAM` : ''}
                  points={ramSeries}
                  strokeColor="#0EA5A4"
                />
              </div>

              <!-- Live Ethernet NIC Traffic -->
              <div class="rounded-2xl border border-slate-200/80 bg-white shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
                <div class="flex flex-wrap items-center justify-between gap-3 border-b border-slate-200/80 px-6 py-4 dark:border-slate-800">
                  <div>
                    <h2 class="text-lg font-semibold text-slate-900 dark:text-white">Live Network Traffic (Ethernet NICs)</h2>
                    <p class="text-xs text-slate-500 dark:text-slate-400">Real-time throughput sampled every 2 seconds</p>
                  </div>
                  {#if latestMetric}
                    <div class="flex items-center gap-4 font-mono text-xs">
                      <span class="rounded-lg bg-teal-50 px-2.5 py-1 font-semibold text-teal-800 dark:bg-teal-950/60 dark:text-teal-300">
                        ↓ RX {formatRate(latestMetric.net_rx_kbps || 0)}
                      </span>
                      <span class="rounded-lg bg-indigo-50 px-2.5 py-1 font-semibold text-indigo-800 dark:bg-indigo-950/60 dark:text-indigo-300">
                        ↑ TX {formatRate(latestMetric.net_tx_kbps || 0)}
                      </span>
                    </div>
                  {/if}
                </div>
                <div class="p-6 space-y-5">
                  <MetricChart
                    title="Total Network Throughput (RX + TX)"
                    currentValue={latestMetric ? formatRate((latestMetric.net_rx_kbps || 0) + (latestMetric.net_tx_kbps || 0)) : '--'}
                    subtitle={latestMetric
                      ? `Total transferred: ↓ ${formatMb(latestMetric.net_total_rx_mb || 0)} · ↑ ${formatMb(latestMetric.net_total_tx_mb || 0)}`
                      : ''}
                    points={netSeries}
                    max={Math.ceil(netPeakKbps)}
                    unit=" KB/s"
                    strokeColor="#4F46E5"
                  />

                  {#if (latestMetric?.net_interfaces || []).length > 0}
                    <div class="overflow-x-auto rounded-xl border border-slate-200/80 dark:border-slate-800">
                      <table class="w-full text-left text-sm">
                        <thead>
                          <tr class="border-b border-slate-200/80 bg-slate-50/70 text-xs font-semibold uppercase tracking-wider text-slate-500 dark:border-slate-800 dark:bg-slate-900/50">
                            <th class="px-4 py-2.5">Interface (NIC)</th>
                            <th class="px-4 py-2.5">Link Speed</th>
                            <th class="px-4 py-2.5">Download (↓ RX)</th>
                            <th class="px-4 py-2.5">Upload (↑ TX)</th>
                            <th class="px-4 py-2.5">Total RX</th>
                            <th class="px-4 py-2.5">Total TX</th>
                          </tr>
                        </thead>
                        <tbody>
                          {#each latestMetric.net_interfaces as nic}
                            <tr class="border-b border-slate-100 last:border-b-0 dark:border-slate-800/60">
                              <td class="px-4 py-2.5 font-mono font-semibold text-slate-900 dark:text-white">{nic.name}</td>
                              <td class="px-4 py-2.5 font-mono text-xs">
                                {#if nic.link_speed_mbps}
                                  <span class="rounded-md bg-emerald-50 px-2 py-0.5 font-semibold text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300">
                                    {nic.link_speed_mbps >= 1000
                                      ? `${nic.link_speed_mbps % 1000 === 0 ? nic.link_speed_mbps / 1000 : (nic.link_speed_mbps / 1000).toFixed(1)} Gbps`
                                      : `${nic.link_speed_mbps} Mbps`}
                                  </span>
                                {:else}
                                  <span class="text-slate-400">Virtual / Auto</span>
                                {/if}
                              </td>
                              <td class="px-4 py-2.5 font-mono text-teal-700 dark:text-teal-400">{formatRate(nic.rx_kbps)}</td>
                              <td class="px-4 py-2.5 font-mono text-indigo-700 dark:text-indigo-400">{formatRate(nic.tx_kbps)}</td>
                              <td class="px-4 py-2.5 font-mono text-slate-600 dark:text-slate-300">{formatMb(nic.total_rx_mb)}</td>
                              <td class="px-4 py-2.5 font-mono text-slate-600 dark:text-slate-300">{formatMb(nic.total_tx_mb)}</td>
                            </tr>
                          {/each}
                        </tbody>
                      </table>
                    </div>
                  {/if}
                </div>
              </div>

              <!-- Hosted Sites & Quick Deploy -->
              <div class="rounded-2xl border border-slate-200/80 bg-white shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
                <div class="flex items-center justify-between border-b border-slate-200/80 px-6 py-4 dark:border-slate-800">
                  <div class="flex items-center gap-3">
                    <h2 class="text-lg font-semibold text-slate-900 dark:text-white">Hosted Sites</h2>
                    <span class="rounded-full bg-slate-100 px-2.5 py-0.5 font-mono text-xs font-semibold text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                      {sites.length}
                    </span>
                  </div>
                  <button
                    type="button"
                    onclick={() => {
                      view = 'sites';
                      selectedSite = null;
                    }}
                    class="text-sm font-semibold text-teal-700 hover:underline dark:text-teal-400"
                  >
                    View All Sites →
                  </button>
                </div>
                {#if sites.length === 0}
                  <div class="p-6">
                    <p class="text-base text-slate-600 dark:text-slate-300">
                      No sites deployed yet. Choose a stack below to launch your first application:
                    </p>
                    <div class="mt-4 grid gap-3.5 sm:grid-cols-2 lg:grid-cols-3">
                      {#each quickDeployStacks as stack}
                        <button
                          type="button"
                          onclick={() => {
                            if (user.role !== 'user') {
                              newSiteType = stack.type;
                              showAddSite = true;
                            }
                          }}
                          class="flex flex-col items-start rounded-xl border border-slate-200/80 bg-slate-50/60 p-4 text-left transition hover:border-teal-600/50 hover:bg-teal-50/40 dark:border-slate-800 dark:bg-slate-900/50 dark:hover:border-teal-500/40 dark:hover:bg-teal-950/30"
                        >
                          <span class="text-base font-semibold text-slate-900 dark:text-white">{stack.name}</span>
                          <span class="mt-1 text-sm text-slate-500 dark:text-slate-400">{stack.desc}</span>
                        </button>
                      {/each}
                    </div>
                  </div>
                {:else}
                  <div class="overflow-x-auto">
                    <table class="w-full text-left text-[15px]">
                      <thead>
                        <tr class="border-b border-slate-200/80 text-xs font-semibold uppercase tracking-wider text-slate-500 dark:border-slate-800">
                          <th class="px-6 py-3.5">Domain</th>
                          <th class="px-6 py-3.5">Stack</th>
                          <th class="px-6 py-3.5">System User</th>
                          <th class="px-6 py-3.5 text-right">Action</th>
                        </tr>
                      </thead>
                      <tbody>
                        {#each sites.slice(0, 6) as s}
                          <tr class="border-b border-slate-100 last:border-b-0 hover:bg-slate-50/70 dark:border-slate-800/60 dark:hover:bg-slate-800/30">
                            <td class="px-6 py-4 font-semibold">
                              <button
                                type="button"
                                onclick={() => openSite(s)}
                                class="text-teal-700 hover:underline dark:text-teal-400"
                              >
                                {s.domain}
                              </button>
                            </td>
                            <td class="px-6 py-4">
                              <span class="rounded-lg bg-slate-100 px-2.5 py-1 text-sm font-medium text-slate-700 dark:bg-slate-800 dark:text-slate-300">
                                {s.site_type} · {s.vhost_template}
                              </span>
                            </td>
                            <td class="px-6 py-4 font-mono text-sm text-slate-600 dark:text-slate-300">{s.site_user}</td>
                            <td class="px-6 py-4 text-right">
                              <button
                                type="button"
                                onclick={() => openSite(s)}
                                class="text-sm font-semibold text-teal-700 hover:underline dark:text-teal-400"
                              >
                                Manage →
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
              {#key selectedSite.id}
                <SiteDetail
                  site={selectedSite}
                  isAdmin={user?.role === 'admin'}
                  tab={siteTab}
                  onTabChange={(t) => (siteTab = t)}
                  onBack={() => {
                    selectedSite = null;
                    loadSites();
                  }}
                  onNotify={notify}
                  onSiteUpdated={(u) => (selectedSite = u)}
                />
              {/key}
            {:else}
              <div class="space-y-6">
                <!-- Sites Hero Header -->
                <div class="rounded-2xl bg-gradient-to-br from-[#0B1F24] via-[#0F2D33] to-[#114247] p-6 text-white shadow-lg shadow-slate-900/10">
                  <div class="flex flex-wrap items-center justify-between gap-4">
                    <div class="space-y-1.5">
                      <div class="text-xs font-semibold uppercase tracking-widest text-teal-300">Hosting Workspace</div>
                      <div class="flex items-center gap-3">
                        <h1 class="text-2xl font-bold tracking-tight text-white lg:text-3xl">Sites</h1>
                        <span class="rounded-full bg-white/10 px-3 py-0.5 font-mono text-sm font-semibold text-teal-100 ring-1 ring-white/15">
                          {sites.length}
                        </span>
                      </div>
                      <p class="text-sm text-slate-300">Manage WordPress, PHP, Node.js, Python, Static HTML, and Reverse Proxy sites.</p>
                    </div>
                    {#if user.role !== 'user'}
                      <button
                        type="button"
                        onclick={() => (showAddSite = true)}
                        class="rounded-xl bg-teal-400 px-4 py-2.5 text-sm font-bold text-slate-950 shadow-md transition hover:bg-teal-300"
                      >
                        + Add Site
                      </button>
                    {/if}
                  </div>
                </div>

                <!-- Search & Filter Toolbar -->
                <div class="flex flex-wrap items-center gap-3 rounded-2xl border border-slate-200/80 bg-white p-4 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
                  <div class="relative min-w-[240px] flex-1 max-w-md">
                    <svg class="pointer-events-none absolute left-3.5 top-1/2 h-4 w-4 -translate-y-1/2 text-slate-400" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                      <circle cx="11" cy="11" r="7" />
                      <path stroke-linecap="round" d="M20 20l-3.5-3.5" />
                    </svg>
                    <input
                      type="text"
                      placeholder="Search domain or site user..."
                      bind:value={siteSearch}
                      oninput={loadSites}
                      class="h-10 w-full rounded-xl border border-slate-200 bg-slate-50/70 pl-10 pr-3.5 text-sm text-slate-800 placeholder:text-slate-400 focus:border-teal-600 focus:bg-white focus:outline-none dark:border-slate-700 dark:bg-slate-900 dark:text-slate-100"
                    />
                  </div>
                  <select
                    bind:value={siteTypeFilter}
                    onchange={loadSites}
                    class="h-10 rounded-xl border border-slate-200 bg-slate-50/70 px-3.5 text-sm font-medium text-slate-700 focus:border-teal-600 focus:bg-white focus:outline-none dark:border-slate-700 dark:bg-slate-900 dark:text-slate-200"
                  >
                    <option value="">All Types</option>
                    <option value="wordpress">WordPress</option>
                    <option value="php">PHP</option>
                    <option value="nodejs">Node.js</option>
                    <option value="static_html">Static HTML</option>
                    <option value="python">Python</option>
                    <option value="reverse_proxy">Reverse Proxy</option>
                  </select>
                  {#if siteSearch || siteTypeFilter}
                    <button
                      type="button"
                      onclick={() => {
                        siteSearch = '';
                        siteTypeFilter = '';
                        loadSites();
                      }}
                      class="rounded-xl border border-slate-200 px-3.5 py-2 text-sm font-medium text-slate-600 hover:bg-slate-50 dark:border-slate-700 dark:text-slate-300 dark:hover:bg-slate-800"
                    >
                      Clear filters
                    </button>
                  {/if}
                </div>

                {#if sites.length === 0}
                  <div class="rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
                    {#if siteSearch || siteTypeFilter}
                      <div class="py-6 text-center">
                        <p class="text-base font-medium text-slate-700 dark:text-slate-200">No sites match your current search or filter.</p>
                        <button
                          type="button"
                          onclick={() => {
                            siteSearch = '';
                            siteTypeFilter = '';
                            loadSites();
                          }}
                          class="mt-3 rounded-xl bg-teal-700 px-4 py-2 text-sm font-semibold text-white hover:bg-teal-800"
                        >
                          Clear filters
                        </button>
                      </div>
                    {:else}
                      <p class="text-base text-slate-600 dark:text-slate-300">
                        No sites deployed yet. Choose a stack below to launch your first website:
                      </p>
                      <div class="mt-4 grid gap-3.5 sm:grid-cols-2 lg:grid-cols-3">
                        {#each quickDeployStacks as stack}
                          <button
                            type="button"
                            onclick={() => {
                              if (user.role !== 'user') {
                                newSiteType = stack.type;
                                showAddSite = true;
                              }
                            }}
                            class="flex flex-col items-start rounded-xl border border-slate-200/80 bg-slate-50/60 p-4 text-left transition hover:border-teal-600/50 hover:bg-teal-50/40 dark:border-slate-800 dark:bg-slate-900/50 dark:hover:border-teal-500/40 dark:hover:bg-teal-950/30"
                          >
                            <span class="text-base font-semibold text-slate-900 dark:text-white">{stack.name}</span>
                            <span class="mt-1 text-sm text-slate-500 dark:text-slate-400">{stack.desc}</span>
                          </button>
                        {/each}
                      </div>
                    {/if}
                  </div>
                {:else}
                  <div class="overflow-x-auto rounded-2xl border border-slate-200/80 bg-white shadow-xs dark:border-slate-800 dark:bg-[#11191D]">
                    <table class="w-full text-left text-[15px]">
                      <thead>
                        <tr class="border-b border-slate-200/80 text-xs font-semibold uppercase tracking-wider text-slate-500 dark:border-slate-800">
                          <th class="px-6 py-3.5">Domain</th>
                          <th class="px-6 py-3.5">Status</th>
                          <th class="px-6 py-3.5">Type</th>
                          <th class="px-6 py-3.5">Template</th>
                          <th class="px-6 py-3.5">Site User</th>
                          <th class="px-6 py-3.5 text-right">Actions</th>
                        </tr>
                      </thead>
                      <tbody>
                        {#each sites as s}
                          <tr class={`border-b border-slate-100 last:border-b-0 hover:bg-slate-50/70 dark:border-slate-800/60 dark:hover:bg-slate-800/30 ${s.enabled === false ? 'opacity-70' : ''}`}>
                            <td class="px-6 py-4 font-semibold">
                              <button type="button" onclick={() => openSite(s)} class="text-teal-700 hover:underline dark:text-teal-400">
                                {s.domain}
                              </button>
                            </td>
                            <td class="px-6 py-4">
                              {#if s.enabled === false}
                                <span class="inline-flex items-center gap-1.5 rounded-full bg-amber-100 px-2.5 py-0.5 text-xs font-semibold text-amber-800 dark:bg-amber-950/60 dark:text-amber-300">
                                  <span class="h-1.5 w-1.5 rounded-full bg-amber-500"></span>
                                  Disabled
                                </span>
                              {:else}
                                <span class="inline-flex items-center gap-1.5 rounded-full bg-emerald-100 px-2.5 py-0.5 text-xs font-semibold text-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300">
                                  <span class="h-1.5 w-1.5 rounded-full bg-emerald-500"></span>
                                  Active
                                </span>
                              {/if}
                            </td>
                            <td class="px-6 py-4">
                              <span class="rounded-lg bg-slate-100 px-2.5 py-1 text-sm font-medium text-slate-700 dark:bg-slate-800 dark:text-slate-300">{s.site_type}</span>
                            </td>
                            <td class="px-6 py-4 text-sm text-slate-500 dark:text-slate-400">{s.vhost_template}</td>
                            <td class="px-6 py-4 font-mono text-sm text-slate-600 dark:text-slate-300">{s.site_user}</td>
                            <td class="px-6 py-4 text-right space-x-4">
                              <button type="button" onclick={() => openSite(s)} class="text-sm font-semibold text-teal-700 hover:underline dark:text-teal-400">Manage →</button>
                              {#if user.role !== 'user'}
                                <button
                                  type="button"
                                  onclick={() => toggleSiteStatus(s)}
                                  class={`text-sm font-medium hover:underline ${s.enabled === false ? 'text-emerald-600 dark:text-emerald-400' : 'text-amber-600 dark:text-amber-400'}`}
                                >
                                  {s.enabled === false ? 'Enable' : 'Disable'}
                                </button>
                                <button type="button" onclick={() => deleteSite(s.id, s.domain)} class="text-sm font-medium text-rose-600 hover:underline">Delete</button>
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
            <AdminArea
              {serverInfo}
              section={adminSection}
              onSectionChange={(sec) => (adminSection = sec)}
              onNotify={notify}
            />
          {/if}
        </main>
      </div>
    </div>

    <!-- Add Site Wizard Modal -->
    {#if showAddSite}
      <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-xs" role="dialog" aria-modal="true">
        <div class="w-full max-w-2xl overflow-hidden rounded-2xl border border-slate-200/80 bg-white shadow-2xl dark:border-slate-800 dark:bg-[#11191D]">
          <div class="flex items-center justify-between bg-gradient-to-r from-[#0B1F24] via-[#0F2D33] to-[#114247] px-6 py-4 text-white">
            <div>
              <div class="text-[11px] font-semibold uppercase tracking-widest text-teal-300">Deploy Application</div>
              <h2 class="text-xl font-bold tracking-tight">Add New Site</h2>
            </div>
            <button type="button" onclick={() => (showAddSite = false)} class="rounded-lg bg-white/10 px-3 py-1.5 text-sm font-medium text-teal-100 transition hover:bg-white/20">Close</button>
          </div>

          <div class="p-6">
            <div class="grid grid-cols-3 gap-2">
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
                  onclick={() => {
                    newSiteType = t.id as any;
                    if (t.id === 'python') {
                      newRuntimeVersion = '3.14';
                      newAppPort = 8000;
                    } else if (t.id === 'nodejs') {
                      newRuntimeVersion = '22';
                      newAppPort = 3000;
                    }
                  }}
                  class="rounded-xl border px-3 py-2.5 text-sm font-semibold transition {newSiteType === t.id
                    ? 'border-teal-700 bg-teal-50 text-teal-800 ring-1 ring-teal-700/20 dark:bg-teal-950/60 dark:text-teal-300'
                    : 'border-slate-200 text-slate-600 hover:bg-slate-50 dark:border-slate-700 dark:text-slate-300 dark:hover:bg-slate-800/60'}"
                >
                  {t.label}
                </button>
              {/each}
            </div>

            <form class="mt-5 space-y-4" onsubmit={createSite}>
              <div class="grid gap-4 md:grid-cols-2">
                <div>
                  <label for="ndom" class="block text-sm font-medium text-slate-700 dark:text-slate-300">Domain Name</label>
                  <input id="ndom" type="text" required placeholder="example.com" bind:value={newDomain} class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900" />
                </div>
                <div>
                  <label for="nuser" class="block text-sm font-medium text-slate-700 dark:text-slate-300">Site User (Linux)</label>
                  <input id="nuser" type="text" required placeholder="siteuser" bind:value={newSiteUser} class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900" />
                </div>
              </div>
              <div>
                <label for="npw" class="block text-sm font-medium text-slate-700 dark:text-slate-300">Site User Password</label>
                <PasswordInput id="npw" bind:value={newSitePass} class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900" />
              </div>

              {#if newSiteType === 'wordpress'}
                <div class="grid gap-4 md:grid-cols-2">
                  <div>
                    <label for="wptitle" class="block text-sm font-medium text-slate-700 dark:text-slate-300">WordPress Site Title</label>
                    <input id="wptitle" type="text" bind:value={newWpTitle} placeholder="My Blog" class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900" />
                  </div>
                  <div>
                    <label for="wppver" class="block text-sm font-medium text-slate-700 dark:text-slate-300">PHP Version</label>
                    <select id="wppver" bind:value={newPhpVersion} class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900">
                      {#each ['8.2', '8.3', '8.4', '8.5', '8.6'] as v}
                        <option value={v}>PHP {v}</option>
                      {/each}
                    </select>
                  </div>
                  <div>
                    <label for="wpadmin" class="block text-sm font-medium text-slate-700 dark:text-slate-300">WP Admin Username</label>
                    <input id="wpadmin" type="text" bind:value={newWpAdmin} class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900" />
                  </div>
                  <div>
                    <label for="wpadminpw" class="block text-sm font-medium text-slate-700 dark:text-slate-300">WP Admin Password</label>
                    <PasswordInput id="wpadminpw" bind:value={newWpAdminPass} class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900" />
                  </div>
                  <div class="md:col-span-2">
                    <label for="wpemail" class="block text-sm font-medium text-slate-700 dark:text-slate-300">WP Admin Email</label>
                    <input id="wpemail" type="email" bind:value={newWpAdminEmail} placeholder="admin@example.com" class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900" />
                  </div>
                  <div class="md:col-span-2">
                    <label for="wpmultisite" class="block text-sm font-medium text-slate-700 dark:text-slate-300">WordPress Mode</label>
                    <select id="wpmultisite" bind:value={newWpMultisite} class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900">
                      <option value="single">Single Site (Standard)</option>
                      <option value="subdirectory">Multisite — Subdirectory (domain.com/site2)</option>
                      <option value="subdomain">Multisite — Subdomain (site2.domain.com)</option>
                    </select>
                  </div>
                </div>
              {:else if newSiteType === 'php'}
                <div class="grid gap-4 md:grid-cols-2">
                  <div>
                    <label for="vtpl" class="block text-sm font-medium text-slate-700 dark:text-slate-300">Application / Framework *</label>
                    <select id="vtpl" bind:value={newVhostTemplate} class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900">
                      <option value="generic_php">Generic PHP</option>
                      <option value="cakephp">CakePHP 5</option>
                      <option value="codeigniter">CodeIgniter 4</option>
                      <option value="contao">Contao 4 / 5</option>
                      <option value="drupal">Drupal 10 / 11</option>
                      <option value="joomla">Joomla 6</option>
                      <option value="laminas">Laminas</option>
                      <option value="laravel">Laravel 12 / 13</option>
                      <option value="magento">Magento 2</option>
                      <option value="matomo">Matomo 5</option>
                      <option value="mautic">Mautic 7</option>
                      <option value="moodle">Moodle 5</option>
                      <option value="neos">Neos 9</option>
                      <option value="nextcloud">Nextcloud 34</option>
                      <option value="owncloud">OwnCloud 12</option>
                      <option value="prestashop">PrestaShop 1.7 / 8</option>
                      <option value="shopware">Shopware 6</option>
                      <option value="slim">Slim 4</option>
                      <option value="symfony">Symfony 7 / 8</option>
                      <option value="typo3">TYPO3 14</option>
                      <option value="whmcs">WHMCS</option>
                      <option value="woocommerce">WooCommerce</option>
                      <option value="wordpress">WordPress</option>
                      <option value="yii">Yii 2</option>
                    </select>
                  </div>
                  <div>
                    <label for="pver" class="block text-sm font-medium text-slate-700 dark:text-slate-300">PHP Version</label>
                    <select id="pver" bind:value={newPhpVersion} class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900">
                      {#each ['8.2', '8.3', '8.4', '8.5', '8.6'] as v}
                        <option value={v}>PHP {v}</option>
                      {/each}
                    </select>
                  </div>
                </div>
              {:else if newSiteType === 'nodejs' || newSiteType === 'python'}
                <div class="grid gap-4 md:grid-cols-2">
                  <div>
                    <label for="rver" class="block text-sm font-medium text-slate-700 dark:text-slate-300">{newSiteType === 'nodejs' ? 'Node.js' : 'Python'} Version</label>
                    {#if newSiteType === 'nodejs'}
                      <select id="rver" bind:value={newRuntimeVersion} class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900">
                        <option value="24">Node.js 24 (Latest)</option>
                        <option value="22">Node.js 22 (LTS)</option>
                        <option value="20">Node.js 20 (LTS)</option>
                      </select>
                    {:else}
                      <select id="rver" bind:value={newRuntimeVersion} class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900">
                        <option value="3.14">Python 3.14 (Latest)</option>
                        <option value="3.13">Python 3.13</option>
                        <option value="3.12">Python 3.12</option>
                      </select>
                    {/if}
                  </div>
                  <div>
                    <label for="aport" class="block text-sm font-medium text-slate-700 dark:text-slate-300">App Port</label>
                    <input id="aport" type="number" bind:value={newAppPort} class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900" />
                  </div>
                </div>
              {:else if newSiteType === 'reverse_proxy'}
                <div>
                  <label for="rpurl" class="block text-sm font-medium text-slate-700 dark:text-slate-300">Reverse Proxy Target URL</label>
                  <input id="rpurl" type="text" bind:value={newProxyUrl} placeholder="http://127.0.0.1:8080" class="mt-1.5 w-full rounded-xl border border-slate-200 px-3.5 py-2.5 text-sm dark:border-slate-700 dark:bg-slate-900" />
                </div>
              {/if}

              {#if createError}
                <div class="rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs font-medium text-rose-700 dark:border-rose-800/60 dark:bg-rose-950/40 dark:text-rose-300">
                  {createError}
                </div>
              {/if}

              {#if creatingSite}
                <div class="rounded-xl border border-teal-200/80 bg-teal-50/70 p-3.5 dark:border-teal-800/60 dark:bg-teal-950/30">
                  <div class="mb-1.5 flex items-center justify-between text-xs font-semibold text-teal-800 dark:text-teal-300">
                    <span>{createStatus || 'Deploying site...'}</span>
                    <span class="tabular-nums">{createProgress}%</span>
                  </div>
                  <div class="h-2 w-full overflow-hidden rounded-full bg-teal-100 dark:bg-teal-900/60">
                    <div
                      class="h-full rounded-full bg-gradient-to-r from-teal-600 to-emerald-500 transition-all duration-300 ease-out"
                      style="width: {createProgress}%"
                    ></div>
                  </div>
                </div>
              {/if}

              <div class="flex justify-end gap-2.5 border-t border-slate-200/80 pt-4 dark:border-slate-800">
                <button type="button" disabled={creatingSite} onclick={() => (showAddSite = false)} class="rounded-xl border border-slate-200 px-4 py-2.5 text-sm font-medium dark:border-slate-700 disabled:opacity-50">Cancel</button>
                <button type="submit" disabled={creatingSite} class="rounded-xl bg-teal-700 px-5 py-2.5 text-sm font-semibold text-white transition hover:bg-teal-800 disabled:opacity-50">
                  {creatingSite
                    ? `Deploying (${createProgress}%)...`
                    : 'Create Site'}
                </button>
              </div>
            </form>
          </div>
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
              {#if user.role !== 'admin'}
                <button type="button" onclick={disable2fa} class="rounded-lg bg-rose-600 px-3 py-1.5 text-sm text-white">Disable 2FA</button>
              {/if}
            </div>
          {:else if totpSetup}
            {#if user.role === 'admin'}
              <p class="mt-1.5 text-xs font-medium text-amber-600 dark:text-amber-400">Two-Factor Authentication is mandatory for Administrator accounts.</p>
            {/if}
            <p class="mt-2 text-xs text-slate-500">Scan QR Code ini di Google Authenticator / Authy, atau masukkan kode unik secara manual:</p>
            {#if totpQrDataUrl}
              <div class="mt-3 flex justify-center">
                <div class="rounded-2xl border border-slate-200 bg-white p-3 shadow-xs">
                  <img src={totpQrDataUrl} alt="2FA QR Code" class="h-44 w-44 select-none" />
                </div>
              </div>
            {/if}
            <div class="mt-3">
              <div class="mb-1 flex items-center justify-between text-[11px] font-medium text-slate-500">
                <span>Secret Key (Manual Setup)</span>
                <button type="button" onclick={copyTotpSecret} class="font-semibold text-teal-700 hover:underline dark:text-teal-400">
                  {copiedTotpSecret ? 'Copied!' : 'Copy'}
                </button>
              </div>
              <code class="block break-all rounded-lg bg-[#F5F7F7] p-2.5 text-center font-mono text-xs select-all dark:bg-slate-800">{totpSetup.secret}</code>
            </div>
            <input
              type="text"
              inputmode="numeric"
              maxlength={6}
              placeholder="Enter 6-digit code"
              bind:value={totpVerifyCode}
              class="mt-3 w-full rounded-lg border border-[#E2E8E9] px-3 py-2 text-center font-mono text-base tracking-[0.25em] dark:border-slate-700 dark:bg-slate-900"
            />
            <div class="mt-4 flex justify-end gap-2">
              {#if user.role === 'admin'}
                <button type="button" onclick={handleLogout} class="rounded-lg border border-[#E2E8E9] px-3 py-1.5 text-sm dark:border-slate-700">Logout</button>
              {:else}
                <button type="button" onclick={() => (show2faModal = false)} class="rounded-lg border border-[#E2E8E9] px-3 py-1.5 text-sm dark:border-slate-700">Cancel</button>
              {/if}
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
