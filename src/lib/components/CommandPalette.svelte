<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { soc } from '$lib/soc.svelte';
	import { toast } from '$lib/toast.svelte';
	import { auth, PERM } from '$lib/auth.svelte';

	interface PaletteItem {
		id: string;
		group: 'Navigate' | 'Incident' | 'Endpoint' | 'ZK Proof';
		title: string;
		subtitle: string;
		run: () => void;
	}

	let { open = $bindable(false) }: { open: boolean } = $props();
	let query = $state('');
	let activeIdx = $state(0);
	let inputEl = $state<HTMLInputElement | null>(null);

	const ROUTES: Array<[string, string, string]> = [
		['/', 'SOC Overview', 'Live KPIs, alerts, and telemetry summary'],
		['/incidents', 'Incidents & Cases', 'Case workbench, process lineage, and traces'],
		['/threats', 'SIEM Threat Hunt', 'Event search, histogram, and CSV/NDJSON export'],
		['/nodes', 'Endpoints', 'Connected Linux/Windows/macOS/BSD hosts'],
		['/inventory/software', 'Software & CVEs', 'SBOM packages and OSV vulnerability sync'],
		['/detectors', 'Detection Rules', 'THOR-* eBPF and correlation rules'],
		['/playbooks', 'SOAR Playbooks', 'Automated containment & webhook workflows'],
		['/registries', 'Threat Intel & Public Registries', 'Sui GlobalRegistry & 108B attestation inspector'],
		['/compliance', 'Posture & Compliance', 'CIS/kernel posture checks across endpoints'],
		['/org', 'Organization & IAM', 'Admins, members, community investigators, and group policies'],
		['/config', 'Org & Bulk Invites', 'Create Organizations, bulk single-use invite codes, and bond endpoints'],
		['/settings', 'Settings', 'Control plane URL and WebSocket preferences']
	];

	const ANON_HIDDEN_ROUTES = new Set(['/nodes', '/inventory/software', '/playbooks', '/compliance', '/config', '/org']);

	let items = $derived.by<PaletteItem[]>(() => {
		const list: PaletteItem[] = [];
		for (const [path, title, subtitle] of ROUTES) {
			if (auth.anonymized && ANON_HIDDEN_ROUTES.has(path)) continue;
			if (path === '/org' && !auth.can(PERM.MANAGE_USERS) && !auth.can(PERM.MANAGE_ADMINS)) continue;
			if (path === '/config' && !auth.can(PERM.MANAGE_FLEET)) continue;
			list.push({
				id: `route:${path}`,
				group: 'Navigate',
				title,
				subtitle: path,
				run: () => void goto(path)
			});
		}
		for (const alert of soc.alerts.slice(0, 12)) {
			list.push({
				id: `alert:${alert.id}`,
				group: 'Incident',
				title: `${alert.id} — ${alert.title}`,
				subtitle: `${alert.hostname} · ${alert.severity} · ${alert.mitre}`,
				run: () => void goto(`/incidents?id=${encodeURIComponent(alert.id)}`)
			});
		}
		for (const ep of soc.endpoints) {
			list.push({
				id: `ep:${ep.hostname}`,
				group: 'Endpoint',
				title: `Inspect ${ep.hostname}`,
				subtitle: `${ep.os} · ${ep.ip} · ${ep.isolated ? 'ISOLATED' : ep.status}`,
				run: () => {
					soc.searchQuery = ep.hostname;
					void goto('/nodes');
				}
			});
			if (auth.can(PERM.LIVE_RESPONSE)) {
				list.push({
					id: `iso:${ep.hostname}`,
					group: 'Endpoint',
					title: `${ep.isolated ? 'Unisolate' : 'Isolate'} ${ep.hostname}`,
					subtitle: `Toggle eBPF/cgroup host isolation on ${ep.ip}`,
					run: () => {
						soc.toggleIsolation(ep.hostname);
						toast.push(`Toggled isolation for ${ep.hostname}`, 'info');
					}
				});
			}
		}
		for (const zk of soc.zkProofs.slice(0, 8)) {
			list.push({
				id: `zk:${zk.id}`,
				group: 'ZK Proof',
				title: `Proof ${zk.id} (${zk.status})`,
				subtitle: `${zk.hostname} · sha256=${zk.binarySha256Hex.slice(0, 16)}...`,
				run: () => void goto(`/registries?proof=${encodeURIComponent(zk.id)}`)
			});
		}
		const q = query.trim().toLowerCase();
		if (!q) return list.slice(0, 14);
		return list
			.filter(
				(i) =>
					i.title.toLowerCase().includes(q) ||
					i.subtitle.toLowerCase().includes(q) ||
					i.group.toLowerCase().includes(q)
			)
			.slice(0, 14);
	});

	$effect(() => {
		if (open) {
			activeIdx = 0;
			setTimeout(() => inputEl?.focus(), 0);
		} else {
			query = '';
		}
	});

	function runItem(item: PaletteItem) {
		open = false;
		item.run();
	}

	function onKeyDown(e: KeyboardEvent) {
		if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
			e.preventDefault();
			open = !open;
			return;
		}
		if (!open) return;
		if (e.key === 'Escape') {
			open = false;
		} else if (e.key === 'ArrowDown') {
			e.preventDefault();
			activeIdx = Math.min(activeIdx + 1, Math.max(0, items.length - 1));
		} else if (e.key === 'ArrowUp') {
			e.preventDefault();
			activeIdx = Math.max(activeIdx - 1, 0);
		} else if (e.key === 'Enter' && items[activeIdx]) {
			e.preventDefault();
			runItem(items[activeIdx]);
		}
	}

	onMount(() => {
		window.addEventListener('keydown', onKeyDown);
		return () => window.removeEventListener('keydown', onKeyDown);
	});
</script>

{#if open}
	<!-- svelte-ignore a11y_click_events_have_key_events -->
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<div class="cp-backdrop" onclick={() => (open = false)}>
		<div class="cp-modal" onclick={(e) => e.stopPropagation()}>
			<div class="cp-head">
				<input
					bind:this={inputEl}
					type="text"
					bind:value={query}
					placeholder="Jump to page, alert ID, hostname, SHA-256, or isolate host..."
				/>
				<span class="kbd mono">ESC</span>
			</div>
			<div class="cp-list">
				{#if items.length === 0}
					<div class="cp-empty">No matching routes, cases, endpoints, or proofs.</div>
				{:else}
					{#each items as item, idx}
						<button
							type="button"
							class="cp-item"
							class:active={idx === activeIdx}
							onmouseenter={() => (activeIdx = idx)}
							onclick={() => runItem(item)}
						>
							<span class="cp-group">{item.group}</span>
							<div class="cp-text">
								<div class="cp-title">{item.title}</div>
								<div class="cp-sub mono">{item.subtitle}</div>
							</div>
						</button>
					{/each}
				{/if}
			</div>
		</div>
	</div>
{/if}

<style>
	.cp-backdrop {
		position: fixed;
		inset: 0;
		background: rgba(5, 8, 15, 0.72);
		display: flex;
		justify-content: center;
		align-items: flex-start;
		padding-top: 10vh;
		z-index: 200;
	}
	.cp-modal {
		width: min(640px, 92vw);
		background: var(--bg-secondary);
		border: 1px solid var(--border-color);
		border-radius: 8px;
		overflow: hidden;
		box-shadow: 0 20px 50px rgba(0, 0, 0, 0.55);
	}
	.cp-head {
		display: flex;
		align-items: center;
		gap: 10px;
		padding: 12px 14px;
		border-bottom: 1px solid var(--border-color);
	}
	.cp-head input {
		flex: 1;
		background: transparent;
		border: none;
		color: var(--text-primary);
		font-size: 0.9rem;
		outline: none;
	}
	.kbd {
		font-size: 0.68rem;
		padding: 2px 6px;
		border: 1px solid var(--border-color);
		border-radius: 4px;
		color: var(--text-secondary);
	}
	.cp-list {
		max-height: 380px;
		overflow-y: auto;
		padding: 6px;
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.cp-item {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 8px 10px;
		border-radius: 6px;
		background: transparent;
		border: 1px solid transparent;
		color: var(--text-primary);
		text-align: left;
		cursor: pointer;
	}
	.cp-item.active {
		background: var(--bg-tertiary);
		border-color: var(--accent-primary);
	}
	.cp-group {
		font-size: 0.68rem;
		text-transform: uppercase;
		font-weight: 600;
		color: var(--accent-primary);
		min-width: 68px;
	}
	.cp-text {
		min-width: 0;
		flex: 1;
	}
	.cp-title {
		font-size: 0.84rem;
		font-weight: 500;
	}
	.cp-sub {
		font-size: 0.72rem;
		color: var(--text-secondary);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.cp-empty {
		padding: 20px;
		text-align: center;
		font-size: 0.82rem;
		color: var(--text-secondary);
	}
</style>

