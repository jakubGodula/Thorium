<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { soc, type EndpointHost } from '$lib/soc.svelte';
	import { apiGet, type ApiEndpointDetail } from '$lib/api';
	import { toast } from '$lib/toast.svelte';
	import PageHeader from '$lib/components/PageHeader.svelte';
	import KpiRow, { type KpiItem } from '$lib/components/KpiRow.svelte';
	import FilterBar from '$lib/components/FilterBar.svelte';
	import DataTable, { type TableColumn } from '$lib/components/DataTable.svelte';
	import StatusBadge from '$lib/components/StatusBadge.svelte';
	import DetailDrawer from '$lib/components/DetailDrawer.svelte';

	interface CommandAck {
		command_id: string;
		hostname: string;
		success: boolean;
		message: string;
		timestamp_unix: number;
	}

	let statusFilter = $state('All');
	let selectedHost = $state<EndpointHost | null>(null);
	let drawerTab = $state<'overview' | 'packages' | 'ports' | 'posture' | 'response'>('overview');
	let remoteDetails = $state<Record<string, ApiEndpointDetail>>({});
	let killPidInput = $state('');
	let quarantinePath = $state('');
	let hostAcks = $state<CommandAck[]>([]);

	async function loadAcks(hostname: string) {
		const res = await apiGet<CommandAck[]>(
			soc.controlPlaneUrl,
			`/api/v1/endpoints/${encodeURIComponent(hostname)}/acks`
		);
		if (res) hostAcks = res;
	}

	onMount(async () => {
		const list = await apiGet<ApiEndpointDetail[]>(soc.controlPlaneUrl, '/api/v1/inventory/endpoints');
		if (list) {
			const map: Record<string, ApiEndpointDetail> = {};
			for (const item of list) map[item.hostname] = item;
			remoteDetails = map;
		}
	});

	let filtered = $derived(
		soc.endpoints.filter((ep) => {
			if (statusFilter === 'Online' && ep.status !== 'Online') return false;
			if (statusFilter === 'Isolated' && !ep.isolated) return false;
			if (statusFilter === 'Offline' && ep.status !== 'Offline') return false;
			if (!soc.searchQuery) return true;
			const q = soc.searchQuery.toLowerCase();
			return (
				ep.hostname.toLowerCase().includes(q) ||
				ep.os.toLowerCase().includes(q) ||
				ep.ip.toLowerCase().includes(q) ||
				ep.kernel.toLowerCase().includes(q)
			);
		})
	);

	let kpis = $derived<KpiItem[]>([
		{ label: 'Total Endpoints', value: soc.endpoints.length },
		{ label: 'Online', value: soc.endpoints.filter((e) => e.status === 'Online').length, tone: 'success' },
		{ label: 'Isolated', value: soc.endpoints.filter((e) => e.isolated).length, tone: 'warning' },
		{ label: 'eBPF Active', value: soc.endpoints.filter((e) => e.ebpfActive).length, tone: 'accent' }
	]);

	const columns: TableColumn[] = [
		{ key: 'host', label: 'Hostname' },
		{ key: 'os', label: 'OS & Kernel' },
		{ key: 'ip', label: 'IP Address', width: '130px' },
		{ key: 'engine', label: 'Enforcement', width: '150px' },
		{ key: 'state', label: 'Status', width: '110px' },
		{ key: 'seen', label: 'Last Seen', width: '100px' }
	];

	let activeDetail = $derived(selectedHost ? remoteDetails[selectedHost.hostname] ?? null : null);

	function sendKillPid(hostname: string) {
		const pid = Number.parseInt(killPidInput, 10);
		if (!Number.isFinite(pid) || pid <= 0) {
			toast.push('Enter a valid PID', 'error');
			return;
		}
		soc.sendEndpointCommand(hostname, { type: 'kill_process', pid });
		toast.push(`Queued KillProcess(${pid}) on ${hostname}`, 'info');
		killPidInput = '';
	}
	function sendDiagnostic(hostname: string, action: 'ps' | 'sockets' | 'disk' | 'kernel_lsm') {
		soc.sendEndpointCommand(hostname, { type: 'run_diagnostic', action });
		toast.push(`Queued diagnostic '${action}' on ${hostname}`, 'info');
		setTimeout(() => void loadAcks(hostname), 3500);
	}

	function sendQuarantine(hostname: string) {
		const path = quarantinePath.trim();
		if (!path) {
			toast.push('Enter a file path to quarantine', 'error');
			return;
		}
		soc.sendEndpointCommand(hostname, { type: 'quarantine_file', path });
		toast.push(`Queued QuarantineFile(${path}) on ${hostname}`, 'info');
		quarantinePath = '';
		setTimeout(() => void loadAcks(hostname), 3500);
	}
</script>

<div class="stack">
	<PageHeader
		title="Endpoint Inventory"
		subtitle="Managed hosts, invite-only enrollment, kernel enforcement health, and live response"
	>
		{#snippet actions()}
			<button class="btn btn-primary" onclick={() => void goto('/config')}>
				Enroll Endpoints (Bulk Invites)
			</button>
		{/snippet}
	</PageHeader>

	<KpiRow items={kpis} />

	<FilterBar
		options={['All', 'Online', 'Isolated', 'Offline']}
		bind:selected={statusFilter}
		bind:search={soc.searchQuery}
		searchPlaceholder="Filter hostname, OS, IP..."
		countLabel="{filtered.length} hosts"
	/>

	<DataTable
		{columns}
		rows={filtered}
		emptyText="No endpoints match the current filter."
		onRowClick={(ep) => {
			selectedHost = ep;
			drawerTab = 'overview';
			void loadAcks(ep.hostname);
		}}
	>
		{#snippet row(ep)}
			<td>
				<div class="host-cell">
					<strong>{ep.hostname}</strong>
					<span class="mono sub">{ep.agentId}</span>
				</div>
			</td>
			<td>
				<div>{ep.os}</div>
				<div class="mono sub">{ep.kernel}</div>
			</td>
			<td class="mono">{ep.ip}</td>
			<td class="muted">{ep.engine}</td>
			<td><StatusBadge value={ep.isolated ? 'Isolated' : ep.status} /></td>
			<td class="mono muted">{ep.lastSeen}</td>
		{/snippet}
	</DataTable>
</div>

<DetailDrawer
	open={Boolean(selectedHost)}
	title={selectedHost?.hostname ?? ''}
	subtitle={selectedHost ? `${selectedHost.os} · ${selectedHost.ip}` : ''}
	onClose={() => (selectedHost = null)}
>
	{#if selectedHost}
		<div class="tabs">
			{#each ['overview', 'response', 'packages', 'ports', 'posture'] as tab}
				<button
					class="tab-btn"
					class:active={drawerTab === tab}
					onclick={() => {
						drawerTab = tab as typeof drawerTab;
						if (tab === 'response' && selectedHost) void loadAcks(selectedHost.hostname);
					}}
				>
					{tab}
				</button>
			{/each}
		</div>

		{#if drawerTab === 'overview'}
			<div class="kv-grid">
				<div><span>Status</span><StatusBadge value={selectedHost.isolated ? 'Isolated' : selectedHost.status} /></div>
				<div><span>Engine</span><strong>{selectedHost.engine}</strong></div>
				<div><span>Kernel</span><code class="mono">{selectedHost.kernel}</code></div>
				<div><span>Prover Mode</span><code class="mono">{selectedHost.proverMode}</code></div>
				{#if activeDetail}
					<div><span>CPU / RAM</span><strong>{activeDetail.cpu_count} vCPU · {activeDetail.memory_mb} MB</strong></div>
					<div><span>Disk</span><strong>{activeDetail.disk_free_gb} / {activeDetail.disk_total_gb} GB free</strong></div>
				{/if}
			</div>

			<div class="action-box">
				<span>Remote Kill Process (PID)</span>
				<div class="inline-form">
					<input type="text" bind:value={killPidInput} placeholder="e.g. 1234" />
					<button class="btn btn-danger" onclick={() => sendKillPid(selectedHost!.hostname)}>Kill PID</button>
				</div>
			</div>
		{:else if drawerTab === 'response'}
			<div class="action-box">
				<span>Run Safe Diagnostic</span>
				<div class="diag-row">
					<button class="btn" onclick={() => sendDiagnostic(selectedHost!.hostname, 'ps')}>Processes (ps)</button>
					<button class="btn" onclick={() => sendDiagnostic(selectedHost!.hostname, 'sockets')}>Sockets (ss)</button>
					<button class="btn" onclick={() => sendDiagnostic(selectedHost!.hostname, 'disk')}>Disk (df)</button>
					<button class="btn" onclick={() => sendDiagnostic(selectedHost!.hostname, 'kernel_lsm')}>Kernel LSM</button>
				</div>
			</div>

			<div class="action-box">
				<span>Quarantine File</span>
				<div class="inline-form">
					<input type="text" bind:value={quarantinePath} placeholder="/tmp/suspicious.bin" />
					<button class="btn btn-danger" onclick={() => sendQuarantine(selectedHost!.hostname)}>Quarantine</button>
				</div>
			</div>

			<div class="ack-head">
				<span>Command Output &amp; Audit Log</span>
				<button class="btn" onclick={() => void loadAcks(selectedHost!.hostname)}>Refresh</button>
			</div>

			{#if hostAcks.length > 0}
				<div class="mini-list">
					{#each hostAcks as ack}
						<div class="ack-card">
							<div class="ack-top">
								<StatusBadge value={ack.success ? 'Passing' : 'Failed'} />
								<span class="mono sub">{ack.command_id}</span>
							</div>
							<pre class="ack-out mono">{ack.message}</pre>
						</div>
					{/each}
				</div>
			{:else}
				<p class="muted">No command responses recorded for {selectedHost.hostname} yet.</p>
			{/if}
		{:else if drawerTab === 'packages'}
			{#if activeDetail && activeDetail.packages.length > 0}
				<div class="mini-list">
					{#each activeDetail.packages.slice(0, 40) as pkg}
						<div class="mini-row">
							<strong>{pkg.name}</strong>
							<span class="mono muted">{pkg.version} ({pkg.manager})</span>
						</div>
					{/each}
				</div>
			{:else}
				<p class="muted">Connect an agent to {soc.controlPlaneUrl} to view live package inventory.</p>
			{/if}
		{:else if drawerTab === 'ports'}
			{#if activeDetail && activeDetail.listening_ports.length > 0}
				<div class="mini-list">
					{#each activeDetail.listening_ports as p}
						<div class="mini-row">
							<span class="mono">{p.protocol.toUpperCase()} :{p.port}</span>
							<span class="mono muted">{p.local_addr}</span>
						</div>
					{/each}
				</div>
			{:else}
				<p class="muted">No listening ports reported yet.</p>
			{/if}
		{:else if drawerTab === 'posture'}
			{#if activeDetail && activeDetail.posture_checks.length > 0}
				<div class="mini-list">
					{#each activeDetail.posture_checks as chk}
						<div class="mini-row">
							<div>
								<strong>{chk.name}</strong>
								<div class="sub">{chk.detail}</div>
							</div>
							<StatusBadge value={chk.passed ? 'Passing' : 'Failed'} />
						</div>
					{/each}
				</div>
			{:else}
				<p class="muted">No posture checks reported yet.</p>
			{/if}
		{/if}
	{/if}

	{#snippet footer()}
		{#if selectedHost}
			<button
				class="btn btn-primary"
				onclick={() => {
					const host = selectedHost!.hostname;
					selectedHost = null;
					void goto(`/threats?host=${encodeURIComponent(host)}`);
				}}
			>
				Live Log Stream
			</button>
			<button
				class="btn"
				onclick={() => {
					soc.sendEndpointCommand(selectedHost!.hostname, { type: 'collect_inventory' });
					toast.push(`Requested inventory refresh on ${selectedHost!.hostname}`, 'info');
				}}
			>
				Refresh Inventory
			</button>
			<button
				class="btn btn-danger"
				onclick={() => {
					soc.toggleIsolation(selectedHost!.hostname);
					selectedHost = { ...selectedHost!, isolated: !selectedHost!.isolated };
					toast.push(`Isolation toggled on ${selectedHost!.hostname}`, 'info');
				}}
			>
				{selectedHost.isolated ? 'Remove Isolation' : 'Isolate Host'}
			</button>
		{/if}
	{/snippet}
</DetailDrawer>

<style>
	.stack { display: flex; flex-direction: column; gap: 16px; }
	.muted { color: var(--text-secondary); font-size: 0.82rem; }
	.sub { font-size: 0.74rem; color: var(--text-secondary); }
	.host-cell { display: flex; flex-direction: column; gap: 2px; }
	.tabs { display: flex; gap: 4px; border-bottom: 1px solid var(--border-color); padding-bottom: 8px; }
	.tab-btn { background: transparent; color: var(--text-secondary); font-size: 0.78rem; padding: 5px 10px; border-radius: 5px; text-transform: capitalize; }
	.tab-btn.active { background: var(--bg-tertiary); color: var(--text-primary); }
	.kv-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 14px; }
	.kv-grid span, .action-box span { display: block; font-size: 0.72rem; color: var(--text-secondary); margin-bottom: 4px; text-transform: uppercase; }
	.action-box { background: var(--bg-primary); border: 1px solid var(--border-color); border-radius: 6px; padding: 12px; }
	.inline-form { display: flex; gap: 8px; }
	.inline-form input { flex: 1; background: var(--bg-secondary); border: 1px solid var(--border-color); border-radius: 6px; padding: 6px 10px; color: var(--text-primary); font-size: 0.82rem; }
	.mini-list { display: flex; flex-direction: column; gap: 6px; }
	.mini-row { display: flex; justify-content: space-between; align-items: center; padding: 8px 10px; background: var(--bg-primary); border: 1px solid var(--border-color); border-radius: 6px; font-size: 0.82rem; }
	.diag-row { display: flex; gap: 6px; flex-wrap: wrap; }
	.ack-head { display: flex; justify-content: space-between; align-items: center; font-size: 0.74rem; color: var(--text-secondary); text-transform: uppercase; }
	.ack-card { background: var(--bg-primary); border: 1px solid var(--border-color); border-radius: 6px; padding: 10px; display: flex; flex-direction: column; gap: 6px; }
	.ack-top { display: flex; justify-content: space-between; align-items: center; }
	.ack-out { font-size: 0.74rem; color: var(--text-primary); white-space: pre-wrap; word-break: break-word; max-height: 180px; overflow-y: auto; }
</style>
