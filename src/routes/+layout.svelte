<script lang="ts">
	import '../app.css';
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { SUI_NETWORK } from '$lib/sui';
	import { agentWs } from '$lib/ws.svelte';
	import { soc } from '$lib/soc.svelte';
	import { wallet, STRICT_OWNERSHIP_GATE } from '$lib/wallet.svelte';
	import { auth, PERM } from '$lib/auth.svelte';
	import ToastHost from '$lib/components/ToastHost.svelte';
	import CommandPalette from '$lib/components/CommandPalette.svelte';
	import WalletGate from '$lib/components/WalletGate.svelte';
	import WalletSwitcher from '$lib/components/WalletSwitcher.svelte';
	import OnboardingWizard from '$lib/components/OnboardingWizard.svelte';

	let { children } = $props();

	let paletteOpen = $state(false);

	let openAlertCount = $derived(soc.alerts.filter((a) => a.status !== 'Resolved').length);

	$effect(() => {
		const connected = wallet.connected;
		const addr = wallet.address;
		const verified = wallet.ownershipVerified;
		if (connected && addr && (!STRICT_OWNERSHIP_GATE || verified)) {
			void auth.refresh();
		} else {
			auth.reset();
		}
	});

	onMount(() => {
		wallet.init();
		const timer = setInterval(() => {
			if (auth.hasAccess && auth.activeOrgId) {
				void soc.syncFromControlPlane();
			}
		}, 5000);
		return () => clearInterval(timer);
	});
</script>

<div class="layout">
	{#if auth.hasAccess && !auth.needsOnboarding}
	<aside class="sidebar">
		<div class="brand">
			<img src="/thorium-logo.svg" alt="Thorium" class="brand-logo" width="30" height="30" />
			<div>
				<div class="brand-name">Thorium</div>
				<div class="brand-sub">XDR · SIEM · Inventory</div>
			</div>
		</div>

		<nav class="nav-scroll">
			<div class="nav-group">
				<div class="nav-label">Monitor</div>
				<ul class="nav-links">
					<li class:active={page.url.pathname === '/'}>
						<a href="/">
							<span>SOC Overview</span>
							{#if openAlertCount > 0}
								<span class="nav-badge danger">{openAlertCount}</span>
							{/if}
						</a>
					</li>
					<li class:active={page.url.pathname.startsWith('/incidents')}>
						<a href="/incidents"><span>Incidents &amp; Cases</span></a>
					</li>
					<li class:active={page.url.pathname.startsWith('/ews')}>
						<a href="/ews">
							<span>Early Warnings (EWS)</span>
							<span class="nav-badge warn">EWS</span>
						</a>
					</li>
					<li class:active={page.url.pathname.startsWith('/threats')}>
						<a href="/threats"><span>SIEM Threat Hunt</span></a>
					</li>
				</ul>
			</div>

			{#if !auth.anonymized}
			<div class="nav-group">
				<div class="nav-label">Inventory</div>
				<ul class="nav-links">
					<li class:active={page.url.pathname.startsWith('/nodes')}>
						<a href="/nodes">
							<span>Endpoints</span>
							<span class="nav-badge muted">{soc.endpoints.length}</span>
						</a>
					</li>
					<li class:active={page.url.pathname.startsWith('/inventory/software')}>
						<a href="/inventory/software"><span>Software &amp; CVEs</span></a>
					</li>
				</ul>
			</div>
			{/if}

			<div class="nav-group">
				<div class="nav-label">Detection &amp; Response</div>
				<ul class="nav-links">
					<li class:active={page.url.pathname.startsWith('/detectors')}>
						<a href="/detectors"><span>Detection Rules</span></a>
					</li>
					{#if !auth.anonymized}
					<li class:active={page.url.pathname.startsWith('/playbooks')}>
						<a href="/playbooks"><span>SOAR Playbooks</span></a>
					</li>
					{/if}
					<li class:active={page.url.pathname.startsWith('/registries')}>
						<a href="/registries"><span>Threat Intel &amp; Lists</span></a>
					</li>
				</ul>
			</div>

			<div class="nav-group">
				<div class="nav-label">Governance</div>
				<ul class="nav-links">
					{#if !auth.anonymized}
					<li class:active={page.url.pathname.startsWith('/compliance')}>
						<a href="/compliance"><span>Posture &amp; Compliance</span></a>
					</li>
					{/if}
					{#if auth.can(PERM.MANAGE_USERS) || auth.can(PERM.MANAGE_ADMINS)}
					<li class:active={page.url.pathname.startsWith('/org')}>
						<a href="/org"><span>Organization &amp; IAM</span></a>
					</li>
					{/if}
					{#if auth.can(PERM.MANAGE_FLEET)}
					<li class:active={page.url.pathname.startsWith('/config')}>
						<a href="/config"><span>Org &amp; Bulk Invites</span></a>
					</li>
					{/if}
					<li class:active={page.url.pathname.startsWith('/settings')}>
						<a href="/settings"><span>Settings</span></a>
					</li>
				</ul>
			</div>
		</nav>

		<div class="sidebar-footer">
			<div class="status-row">
				<span class="dot ok"></span>
				<span>Sui {SUI_NETWORK}</span>
			</div>
			<div class="status-row">
				<span class="dot" class:ok={agentWs.status === 'connected'}></span>
				<span>Agent WS: {agentWs.status}</span>
			</div>
			<div class="status-row">
				<span class="dot" class:ok={soc.controlPlaneOnline}></span>
				<span>Control Plane: {soc.controlPlaneOnline ? 'Online' : 'Offline'}</span>
			</div>
		</div>
	</aside>
	{/if}

	<main class="main-area">
		<header class="topbar">
			<div class="search-wrap">
				<input
					type="text"
					bind:value={soc.searchQuery}
					placeholder="Search hostname, SHA-256, IP, MITRE ID..."
				/>
			</div>
			<div class="topbar-right">
				{#if wallet.connected && auth.orgs.length > 0}
					<select
						class="org-select"
						value={auth.activeOrgId ?? ''}
						onchange={(e) => auth.selectOrg((e.currentTarget as HTMLSelectElement).value)}
						title="Active Organization"
					>
						{#each auth.orgs as org}
							<option value={org.org_id}>{org.name}</option>
						{/each}
					</select>
					<span class="role-badge" class:anon={auth.anonymized} title="Active Group Policy Role">
						{auth.role}
					</span>
				{/if}
				<button class="btn mono" onclick={() => (paletteOpen = true)} title="Command Palette">
					⌘K
				</button>
				<div class="time-pills">
					{#each ['15m', '1h', '24h', '7d'] as range}
						<button
							class="time-btn"
							class:active={soc.timeRange === range}
							onclick={() => (soc.timeRange = range as '15m' | '1h' | '24h' | '7d')}
						>
							{range}
						</button>
					{/each}
				</div>
				{#if wallet.connected}
					<WalletSwitcher />
				{:else}
					<button
						class="btn btn-primary slush-top-btn"
						disabled={wallet.connecting}
						onclick={() => void wallet.connectSlush()}
					>
						<img src={wallet.slushIcon} alt="" width="16" height="16" style="border-radius:3px" />
						<span>{wallet.connecting ? 'Connecting...' : 'Sign in with Slush'}</span>
					</button>
				{/if}
			</div>
		</header>

		<div class="page-body">
			{#if !auth.hasAccess}
				<WalletGate />
			{:else if auth.needsOnboarding}
				<OnboardingWizard />
			{:else}
				{#if auth.anonymized}
					<div class="anon-banner">
						<strong>Anonymized Investigator Mode:</strong>
						Viewing <em>{auth.active?.name}</em> under Group Policy <code>{auth.role}</code> — hostnames, internal IPs, users, and file paths are redacted server-side. Live response and raw inventory are disabled.
					</div>
				{/if}
				{@render children()}
			{/if}
		</div>
	</main>
</div>

<CommandPalette bind:open={paletteOpen} />
<ToastHost />

<style>
	.layout {
		display: flex;
		height: 100vh;
		width: 100vw;
		background: var(--bg-primary);
	}

	.sidebar {
		width: 240px;
		flex-shrink: 0;
		background: var(--bg-secondary);
		border-right: 1px solid var(--border-color);
		display: flex;
		flex-direction: column;
		padding: 16px 12px;
		gap: 16px;
	}

	.brand {
		display: flex;
		align-items: center;
		gap: 10px;
		padding: 0 6px 12px;
		border-bottom: 1px solid var(--border-color);
	}

	.brand-logo {
		display: block;
		flex-shrink: 0;
	}
	.slush-top-btn {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}

	.brand-name {
		font-weight: 600;
		font-size: 0.95rem;
		line-height: 1.2;
	}

	.brand-sub {
		font-size: 0.7rem;
		color: var(--text-secondary);
	}

	.nav-scroll {
		flex: 1;
		overflow-y: auto;
		display: flex;
		flex-direction: column;
		gap: 16px;
	}

	.nav-group {
		display: flex;
		flex-direction: column;
		gap: 4px;
	}

	.nav-label {
		font-size: 0.68rem;
		font-weight: 600;
		text-transform: uppercase;
		letter-spacing: 0.06em;
		color: var(--text-secondary);
		padding: 0 8px;
	}

	.nav-links {
		list-style: none;
		display: flex;
		flex-direction: column;
		gap: 1px;
	}

	.nav-links a {
		display: flex;
		justify-content: space-between;
		align-items: center;
		padding: 7px 8px;
		border-radius: 6px;
		font-size: 0.84rem;
		color: var(--text-secondary);
	}

	.nav-links a:hover {
		background: var(--bg-tertiary);
		color: var(--text-primary);
	}

	.nav-links li.active a {
		background: var(--bg-tertiary);
		color: var(--text-primary);
		font-weight: 500;
	}

	.nav-badge {
		font-size: 0.7rem;
		font-weight: 600;
		padding: 1px 6px;
		border-radius: 4px;
		font-variant-numeric: tabular-nums;
	}

	.nav-badge.danger {
		background: rgba(229, 72, 77, 0.16);
		color: #f87171;
	}

	.nav-badge.muted {
		background: var(--bg-primary);
		color: var(--text-secondary);
		border: 1px solid var(--border-color);
	}

	.sidebar-footer {
		padding-top: 12px;
		border-top: 1px solid var(--border-color);
		display: flex;
		flex-direction: column;
		gap: 6px;
	}

	.status-row {
		display: flex;
		align-items: center;
		gap: 8px;
		font-size: 0.76rem;
		color: var(--text-secondary);
		padding: 0 4px;
	}

	.dot {
		width: 7px;
		height: 7px;
		border-radius: 50%;
		background: #4b5563;
	}

	.dot.ok {
		background: var(--success);
	}

	.main-area {
		flex: 1;
		display: flex;
		flex-direction: column;
		min-width: 0;
	}

	.topbar {
		height: 54px;
		padding: 0 24px;
		border-bottom: 1px solid var(--border-color);
		background: var(--bg-secondary);
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 16px;
	}

	.search-wrap {
		flex: 1;
		max-width: 440px;
	}

	.search-wrap input {
		width: 100%;
		background: var(--bg-primary);
		border: 1px solid var(--border-color);
		border-radius: 6px;
		padding: 6px 10px;
		color: var(--text-primary);
		font-size: 0.82rem;
		outline: none;
	}

	.search-wrap input:focus {
		border-color: var(--accent-primary);
	}

	.topbar-right {
		display: flex;
		align-items: center;
		gap: 10px;
	}

	.time-pills {
		display: flex;
		background: var(--bg-primary);
		border: 1px solid var(--border-color);
		border-radius: 6px;
		padding: 2px;
	}

	.time-btn {
		background: transparent;
		color: var(--text-secondary);
		font-size: 0.76rem;
		padding: 4px 8px;
		border-radius: 4px;
	}

	.time-btn.active {
		background: var(--bg-tertiary);
		color: var(--text-primary);
	}

	.page-body {
		flex: 1;
		overflow-y: auto;
		padding: 22px 24px;
	}

	.org-select {
		background: var(--bg-primary);
		border: 1px solid var(--border-color);
		border-radius: 6px;
		padding: 5px 10px;
		color: var(--text-primary);
		font-size: 0.8rem;
		font-weight: 500;
		max-width: 200px;
	}

	.role-badge {
		font-size: 0.72rem;
		font-weight: 600;
		padding: 3px 8px;
		border-radius: 999px;
		background: rgba(59, 130, 246, 0.14);
		color: var(--accent-primary);
		border: 1px solid rgba(59, 130, 246, 0.28);
		white-space: nowrap;
	}

	.role-badge.anon {
		background: rgba(245, 158, 11, 0.14);
		color: #f59e0b;
		border-color: rgba(245, 158, 11, 0.35);
	}

	.anon-banner {
		margin-bottom: 16px;
		padding: 10px 14px;
		border-radius: 8px;
		background: rgba(245, 158, 11, 0.1);
		border: 1px solid rgba(245, 158, 11, 0.32);
		color: #fbbf24;
		font-size: 0.82rem;
		line-height: 1.45;
	}

	.anon-banner code {
		background: rgba(0, 0, 0, 0.25);
		padding: 1px 5px;
		border-radius: 4px;
	}
</style>
