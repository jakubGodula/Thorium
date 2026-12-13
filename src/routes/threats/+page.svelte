<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { soc, type SiemLog } from '$lib/soc.svelte';
	import { agentWs } from '$lib/ws.svelte';
	import { apiGet } from '$lib/api';
	import PageHeader from '$lib/components/PageHeader.svelte';
	import FilterBar from '$lib/components/FilterBar.svelte';
	import DataTable, { type TableColumn } from '$lib/components/DataTable.svelte';
	import StatusBadge from '$lib/components/StatusBadge.svelte';
	import DetailDrawer from '$lib/components/DetailDrawer.svelte';
	import LiveProcessTree from '$lib/components/LiveProcessTree.svelte';

	let category = $state('All');
	let viewMode = $state<'table' | 'tree'>('table');
	let selectedLog = $state<SiemLog | null>(null);
	let histogram = $state<Array<{ ts: number; count: number }>>([]);

	onMount(async () => {
		const qParam = page.url.searchParams.get('q');
		if (qParam) {
			soc.searchQuery = qParam;
		}
		const hostParam = page.url.searchParams.get('host') ?? '';
		if (hostParam) {
			soc.searchQuery = hostParam;
		}
		agentWs.connectForHost(soc.controlPlaneUrl, hostParam);
		const hist = await apiGet<Array<{ ts: number; count: number }>>(
			soc.controlPlaneUrl,
			'/api/v1/siem/histogram'
		);
		if (hist) histogram = hist;
	});

	let maxBucket = $derived(Math.max(1, ...histogram.map((b) => b.count)));

	function downloadExport(format: 'ndjson' | 'csv') {
		let content = '';
		if (format === 'ndjson') {
			content = mergedLogs.map((l) => JSON.stringify(l)).join('\n');
		} else {
			const header = 'id,timestamp,hostname,category,event,risk,detail';
			const rows = mergedLogs.map(
				(l) =>
					`"${l.id}","${l.timestamp}","${l.hostname}","${l.category}","${l.event}","${l.risk}","${l.detail.replace(/"/g, '""')}"`
			);
			content = [header, ...rows].join('\n');
		}
		const blob = new Blob([content], { type: 'text/plain;charset=utf-8' });
		const url = URL.createObjectURL(blob);
		const a = document.createElement('a');
		a.href = url;
		a.download = `thorium-siem-export.${format}`;
		a.click();
		URL.revokeObjectURL(url);
	}

	function formatWsDetail(data: unknown): string {
		if (Array.isArray(data)) {
			const names = data
				.slice(0, 5)
				.map((p) => (p && typeof p === 'object' ? String((p as Record<string, unknown>).name ?? (p as Record<string, unknown>).comm ?? '') : ''))
				.filter(Boolean)
				.join(', ');
			return `Process snapshot (${data.length} procs): ${names}${data.length > 5 ? ', ...' : ''}`;
		}
		if (data && typeof data === 'object') {
			const d = data as Record<string, unknown>;
			if (typeof d.summary === 'string' && d.summary.trim() && !d.summary.includes('0000000000000000')) {
				return d.summary;
			}
			if ('blocked' in d || 'binary_sha256' in d || 'pid' in d) {
				const target = String(d.binary_path ?? d.comm ?? d.name ?? (d.pid ? `pid:${d.pid}` : 'exec'));
				const status = d.blocked ? 'BLOCKED (-EPERM)' : 'traced exec';
				const pidPart = d.pid ? `pid=${d.pid}` : '';
				const ppidPart = d.ppid ? `, ppid=${d.ppid}` : '';
				const uidPart = d.uid !== undefined ? `, uid=${d.uid}` : '';
				const sha = typeof d.binary_sha256 === 'string' ? d.binary_sha256 : '';
				const hasRealSha = sha.length >= 16 && !/^0+$/.test(sha);
				const shaPart = hasRealSha ? `, sha256=${sha.slice(0, 16)}...` : '';
				return `Kernel eBPF LSM ${status}: ${target} (${pidPart}${ppidPart}${uidPart}${shaPart})`;
			}
		}
		return JSON.stringify(data).slice(0, 96);
	}

	let mergedLogs = $derived.by(() => {
		const live: SiemLog[] = agentWs.events.map((ev, idx) => {
			const d = (ev.data && typeof ev.data === 'object' && !Array.isArray(ev.data)
				? ev.data
				: {}) as Record<string, unknown>;
			const cat = (ev.category ??
				(ev.ebpf_active
					? 'eBPF Block'
					: ev.event_type.includes('socket') || ev.event_type.includes('tcp') || ev.event_type.includes('udp')
						? 'Network'
						: ev.event_type.includes('auth') || ev.event_type.includes('sudo')
							? 'Auth'
							: 'Process')) as SiemLog['category'];
			const risk = (ev.severity ?? (ev.ebpf_active ? 'Critical' : 'Low')) as SiemLog['risk'];
			const ip = String(d.remote_ip ?? d.peer ?? '127.0.0.1');
			return {
				id: `WS-${idx}`,
				timestamp: ev.timestamp.replace('T', ' ').slice(0, 19),
				hostname: ev.hostname ?? 'agent-ws',
				category: cat,
				event: ev.event_type,
				detail: formatWsDetail(ev.data),
				ip,
				risk
			};
		});
		return [...live, ...soc.siemLogs].filter((l) => {
			if (category !== 'All' && l.category !== category) return false;
			if (!soc.searchQuery) return true;
			const q = soc.searchQuery.toLowerCase();
			return (
				l.hostname.toLowerCase().includes(q) ||
				l.event.toLowerCase().includes(q) ||
				l.detail.toLowerCase().includes(q) ||
				l.ip.toLowerCase().includes(q)
			);
		});
	});

	const columns: TableColumn[] = [
		{ key: 'time', label: 'Timestamp', width: '165px' },
		{ key: 'host', label: 'Hostname', width: '175px' },
		{ key: 'cat', label: 'Category', width: '120px' },
		{ key: 'event', label: 'Event', width: '160px' },
		{ key: 'detail', label: 'Summary' },
		{ key: 'risk', label: 'Severity', width: '100px' }
	];
</script>

<div class="stack">
	<PageHeader
		title="SIEM Threat Hunt"
		subtitle={agentWs.selectedHost
			? `Live WebSocket telemetry stream for ${agentWs.selectedHost} (${agentWs.status})`
			: `Live WebSocket telemetry stream across all endpoints (${agentWs.status})`}
	>
		{#snippet actions()}
			<button class="btn" class:btn-primary={viewMode === 'table'} onclick={() => (viewMode = 'table')}>
				Table View
			</button>
			<button class="btn" class:btn-primary={viewMode === 'tree'} onclick={() => (viewMode = 'tree')}>
				Process Tree ({agentWs.events.length})
			</button>
			<button class="btn" onclick={() => (agentWs.paused = !agentWs.paused)}>
				{agentWs.paused ? 'Resume' : 'Pause'}
			</button>
			<button class="btn" onclick={() => agentWs.clear()}>Clear</button>
			<button class="btn" onclick={() => downloadExport('csv')}>Export CSV</button>
			<button class="btn" onclick={() => downloadExport('ndjson')}>Export NDJSON</button>
		{/snippet}
	</PageHeader>

	{#if histogram.length > 0}
		<div class="panel hist-box">
			<div class="hist-label">Event Volume Timeline ({histogram.length} buckets)</div>
			<div class="hist-bars">
				{#each histogram as b}
					<div
						class="hist-bar"
						style="height: {Math.max(8, Math.round((b.count / maxBucket) * 44))}px"
						title="{new Date(b.ts * 1000).toISOString().slice(11, 19)}: {b.count} events"
					></div>
				{/each}
			</div>
		</div>
	{/if}

	<FilterBar
		options={['All', 'Process', 'Network', 'Auth', 'eBPF Block']}
		bind:selected={category}
		bind:search={soc.searchQuery}
		searchPlaceholder="Query host, event, IP, detail..."
		countLabel="{mergedLogs.length} events"
	/>

	{#if viewMode === 'tree'}
		<LiveProcessTree events={agentWs.events} />
	{:else}
		<DataTable
			{columns}
			rows={mergedLogs}
			emptyText="No telemetry events match your query."
			onRowClick={(l) => (selectedLog = l)}
		>
			{#snippet row(log)}
				<td class="mono muted">{log.timestamp}</td>
				<td class="mono"><strong>{log.hostname}</strong></td>
				<td><StatusBadge value={log.category} /></td>
				<td class="mono">{log.event}</td>
				<td class="muted">{log.detail}</td>
				<td><StatusBadge value={log.risk} /></td>
			{/snippet}
		</DataTable>
	{/if}
</div>

<DetailDrawer
	open={Boolean(selectedLog)}
	title={selectedLog?.event ?? ''}
	subtitle={selectedLog ? `${selectedLog.id} · ${selectedLog.hostname}` : ''}
	onClose={() => (selectedLog = null)}
>
	{#if selectedLog}
		<pre class="json-box mono">{JSON.stringify(selectedLog, null, 2)}</pre>
	{/if}
</DetailDrawer>

<style>
	.stack { display: flex; flex-direction: column; gap: 16px; }
	.muted { color: var(--text-secondary); }
	.json-box {
		background: var(--bg-primary);
		border: 1px solid var(--border-color);
		border-radius: 6px;
		padding: 12px;
		font-size: 0.78rem;
		overflow-x: auto;
	}
	.hist-box { padding: 12px 14px; display: flex; flex-direction: column; gap: 8px; }
	.hist-label { font-size: 0.72rem; color: var(--text-secondary); text-transform: uppercase; font-weight: 600; }
	.hist-bars { display: flex; align-items: flex-end; gap: 6px; height: 48px; }
	.hist-bar { flex: 1; background: var(--accent-primary); border-radius: 3px 3px 0 0; opacity: 0.85; }
</style>
