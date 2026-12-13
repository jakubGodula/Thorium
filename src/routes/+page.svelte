<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { fetchGlobalRegistry, buildPublishBlockingRuleTx } from '$lib/sui';
	import { soc, type SocAlert, type ZkProofItem } from '$lib/soc.svelte';
	import { toast } from '$lib/toast.svelte';
	import PageHeader from '$lib/components/PageHeader.svelte';
	import KpiRow, { type KpiItem } from '$lib/components/KpiRow.svelte';
	import FilterBar from '$lib/components/FilterBar.svelte';
	import DataTable, { type TableColumn } from '$lib/components/DataTable.svelte';
	import StatusBadge from '$lib/components/StatusBadge.svelte';
	import DetailDrawer from '$lib/components/DetailDrawer.svelte';

	let severityFilter = $state('All');
	let selectedAlert = $state<SocAlert | null>(null);
	let selectedProof = $state<ZkProofItem | null>(null);
	let registryInfo = $state<{ verifiedBinaryCount: number; nextRuleId: number } | null>(null);

	onMount(async () => {
		try {
			const reg = await fetchGlobalRegistry();
			if (reg) registryInfo = reg;
		} catch {
			// Offline or devnet unreachable
		}
	});

	let filteredAlerts = $derived(
		soc.alerts.filter((a) => {
			if (severityFilter !== 'All' && a.severity !== severityFilter) return false;
			if (!soc.searchQuery) return true;
			const q = soc.searchQuery.toLowerCase();
			return (
				a.hostname.toLowerCase().includes(q) ||
				a.title.toLowerCase().includes(q) ||
				a.mitre.toLowerCase().includes(q) ||
				a.binarySha256.toLowerCase().includes(q)
			);
		})
	);

	let kpis = $derived<KpiItem[]>([
		{
			label: 'Open Detections',
			value: soc.alerts.filter((a) => a.status !== 'Resolved').length,
			tone: 'danger',
			hint: 'Active triage queue'
		},
		{
			label: 'Managed Endpoints',
			value: soc.endpoints.length,
			tone: 'default',
			hint: `${soc.endpoints.filter((e) => e.status === 'Online').length} online`
		},
		{
			label: 'Isolated Hosts',
			value: soc.endpoints.filter((e) => e.isolated).length,
			tone: 'warning',
			hint: 'Network quarantine active'
		},
		{
			label: 'On-Chain Rules',
			value: registryInfo?.nextRuleId ?? '—',
			tone: 'accent',
			hint: `${registryInfo?.verifiedBinaryCount ?? 0} verified binaries`
		}
	]);

	const columns: TableColumn[] = [
		{ key: 'time', label: 'Time', width: '160px' },
		{ key: 'sev', label: 'Severity', width: '100px' },
		{ key: 'host', label: 'Hostname', width: '170px' },
		{ key: 'title', label: 'Detection' },
		{ key: 'mitre', label: 'MITRE', width: '100px' },
		{ key: 'zk', label: 'zkVM', width: '130px' },
		{ key: 'status', label: 'Status', width: '120px' }
	];

	const zkColumns: TableColumn[] = [
		{ key: 'time', label: 'Time', width: '160px' },
		{ key: 'host', label: 'Endpoint', width: '170px' },
		{ key: 'prover', label: 'Prover Endpoint', width: '210px' },
		{ key: 'hash', label: 'Binary SHA-256' },
		{ key: 'curve', label: 'Curve', width: '90px' },
		{ key: 'status', label: 'Status', width: '110px' }
	];

	function updateStatus(alert: SocAlert, status: SocAlert['status']) {
		soc.setAlertStatus(alert.id, status);
		selectedAlert = { ...alert, status };
		toast.push(`Alert ${alert.id} marked ${status}`, 'success');
	}

	function banHash(alert: SocAlert) {
		soc.sendEndpointCommand(alert.hostname, { type: 'ban_hash', sha256_hex: alert.binarySha256 });
		try {
			buildPublishBlockingRuleTx(1, alert.title, alert.binarySha256);
			toast.push(`Queued BanHash on ${alert.hostname} & built Sui PTB`, 'success');
		} catch {
			toast.push(`Queued BanHash on ${alert.hostname}`, 'info');
		}
	}
	let matchingTraces = $derived(
		selectedAlert
			? soc.siemLogs.filter((l) => l.hostname === selectedAlert!.hostname).slice(0, 5)
			: []
	);

	function openTraceInSiem(alert: SocAlert) {
		soc.searchQuery = alert.hostname;
		const id = alert.id;
		selectedAlert = null;
		void goto(`/threats?q=${encodeURIComponent(alert.hostname)}&alert=${encodeURIComponent(id)}`);
	}

	function openInIncidents(alert: SocAlert) {
		const id = alert.id;
		selectedAlert = null;
		void goto(`/incidents?id=${encodeURIComponent(id)}`);
	}
</script>

<div class="stack">
	<PageHeader
		title="SOC Overview"
		subtitle="Real-time XDR detection queue, host containment, and Sui zkVM attestation"
	/>

	<KpiRow items={kpis} />

	<FilterBar
		options={['All', 'Critical', 'High', 'Medium', 'Low']}
		bind:selected={severityFilter}
		bind:search={soc.searchQuery}
		searchPlaceholder="Filter detections..."
		countLabel="{filteredAlerts.length} detections"
	/>

	<DataTable
		{columns}
		rows={filteredAlerts}
		emptyText="No detections match the current filter."
		onRowClick={(a) => (selectedAlert = a)}
	>
		{#snippet row(alert)}
			<td class="mono muted">{alert.timestamp}</td>
			<td><StatusBadge value={alert.severity} /></td>
			<td class="mono"><strong>{alert.hostname}</strong></td>
			<td>{alert.title}</td>
			<td class="mono muted">{alert.mitre}</td>
			<td><StatusBadge value={alert.zkStatus} /></td>
			<td><StatusBadge value={alert.status} /></td>
		{/snippet}
	</DataTable>

	<div class="section-title">zkVM Proof Attestations ({soc.zkProofs.length})</div>
	<DataTable
		columns={zkColumns}
		rows={soc.zkProofs}
		emptyText="No zkVM proofs recorded yet."
		onRowClick={(z) => (selectedProof = z)}
	>
		{#snippet row(zk)}
			<td class="mono muted">{zk.timestamp}</td>
			<td class="mono"><strong>{zk.hostname}</strong></td>
			<td class="mono muted">{zk.proverEndpoint}</td>
			<td class="mono muted">{zk.binarySha256Hex.slice(0, 24)}...</td>
			<td class="mono">{zk.curveId === 0 ? 'BN254' : `C${zk.curveId}`}</td>
			<td><StatusBadge value={zk.status === 'proved' ? 'Verified on Sui' : zk.status} /></td>
		{/snippet}
	</DataTable>
</div>

<DetailDrawer
	open={Boolean(selectedAlert)}
	title={selectedAlert?.title ?? ''}
	subtitle={selectedAlert ? `${selectedAlert.id} · ${selectedAlert.hostname} (${selectedAlert.sourceIp})` : ''}
	onClose={() => (selectedAlert = null)}
>
	{#if selectedAlert}
		<div class="kv-grid">
			<div><span>Severity</span><StatusBadge value={selectedAlert.severity} /></div>
			<div><span>Status</span><StatusBadge value={selectedAlert.status} /></div>
			<div><span>MITRE ATT&amp;CK</span><code class="mono">{selectedAlert.mitre}</code></div>
			<div><span>Enforcement</span><StatusBadge value={selectedAlert.action} /></div>
			<div><span>zkVM Attestation</span><StatusBadge value={selectedAlert.zkStatus} /></div>
			<div><span>Source IP</span><code class="mono">{selectedAlert.sourceIp}</code></div>
		</div>

		<div class="hash-box">
			<span>Binary SHA-256</span>
			<code class="mono">{selectedAlert.binarySha256}</code>
		</div>

		<div class="trace-section">
			<div class="trace-header">
				<span>Execution Trace &amp; Related Telemetry</span>
				<div class="trace-links">
					<button class="btn" onclick={() => openTraceInSiem(selectedAlert!)}>
						Full Trace in SIEM →
					</button>
					<button class="btn" onclick={() => openInIncidents(selectedAlert!)}>
						Case Workbench →
					</button>
				</div>
			</div>

			<div class="trace-meta mono">
				<div><strong>Path:</strong> {selectedAlert.binaryPath ?? '/usr/bin/unknown'}</div>
				<div><strong>PID:</strong> {selectedAlert.pid ?? '—'} · <strong>Rule:</strong> {selectedAlert.ruleId ?? selectedAlert.mitre}</div>
			</div>

			{#if matchingTraces.length > 0}
				<div class="trace-list">
					{#each matchingTraces as tr}
						<div class="trace-row">
							<div class="trace-top">
								<span class="mono">{tr.event}</span>
								<span class="mono muted">{tr.timestamp}</span>
							</div>
							<div class="muted">{tr.detail}</div>
						</div>
					{/each}
				</div>
			{:else}
				<p class="muted">No correlated SIEM traces found for {selectedAlert.hostname}.</p>
			{/if}
		</div>
	{/if}

	{#snippet footer()}
		{#if selectedAlert}
			<button class="btn" onclick={() => updateStatus(selectedAlert!, 'Investigating')}>Investigate</button>
			<button class="btn btn-primary" onclick={() => updateStatus(selectedAlert!, 'Resolved')}>Resolve</button>
			<button
				class="btn btn-danger"
				onclick={() => {
					soc.toggleIsolation(selectedAlert!.hostname);
					toast.push(`Toggled isolation on ${selectedAlert!.hostname}`, 'info');
				}}
			>
				Toggle Isolation
			</button>
			<button class="btn" onclick={() => banHash(selectedAlert!)}>Ban Hash</button>
		{/if}
	{/snippet}
</DetailDrawer>

<DetailDrawer
	open={Boolean(selectedProof)}
	title="zkVM Proof Attestation Trace"
	subtitle={selectedProof ? `${selectedProof.id} · ${selectedProof.hostname} → ${selectedProof.proverEndpoint}` : ''}
	onClose={() => (selectedProof = null)}
>
	{#if selectedProof}
		<div class="kv-grid">
			<div><span>Status</span><StatusBadge value={selectedProof.status === 'proved' ? 'Verified on Sui' : selectedProof.status} /></div>
			<div><span>Curve</span><code class="mono">{selectedProof.curveId === 0 ? 'BN254 (0)' : selectedProof.curveId}</code></div>
			<div><span>Pattern ID</span><code class="mono">#{selectedProof.behaviorPatternId}</code></div>
			<div><span>Prover</span><code class="mono">{selectedProof.proverEndpoint}</code></div>
		</div>
		<div class="hash-box">
			<span>Binary SHA-256</span>
			<code class="mono">{selectedProof.binarySha256Hex}</code>
		</div>
		<div class="hash-box">
			<span>Verifying Key (bytes)</span>
			<code class="mono">{selectedProof.verifyingKeyHex}</code>
		</div>
		<div class="hash-box">
			<span>Canonical Public Inputs (100 bytes)</span>
			<code class="mono">{selectedProof.publicInputsHex}</code>
		</div>
		<div class="hash-box">
			<span>Groth16 Proof Points</span>
			<code class="mono">{selectedProof.proofPointsHex}</code>
		</div>
	{/if}
</DetailDrawer>

<style>
	.stack { display: flex; flex-direction: column; gap: 16px; }
	.section-title { font-size: 0.86rem; font-weight: 600; color: var(--text-secondary); text-transform: uppercase; letter-spacing: 0.04em; margin-top: 8px; }
	.muted { color: var(--text-secondary); }
	.kv-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 14px; }
	.kv-grid span, .hash-box span { display: block; font-size: 0.72rem; color: var(--text-secondary); margin-bottom: 4px; text-transform: uppercase; }
	.hash-box { background: var(--bg-primary); border: 1px solid var(--border-color); border-radius: 6px; padding: 10px 12px; word-break: break-all; font-size: 0.8rem; }
	.trace-section { display: flex; flex-direction: column; gap: 10px; border-top: 1px solid var(--border-color); padding-top: 14px; }
	.trace-header { display: flex; justify-content: space-between; align-items: center; gap: 8px; flex-wrap: wrap; }
	.trace-header span { font-size: 0.72rem; color: var(--text-secondary); text-transform: uppercase; font-weight: 600; }
	.trace-links { display: flex; gap: 6px; }
	.trace-meta { background: var(--bg-primary); border: 1px solid var(--border-color); border-radius: 6px; padding: 10px 12px; font-size: 0.78rem; display: flex; flex-direction: column; gap: 4px; }
	.trace-list { display: flex; flex-direction: column; gap: 6px; }
	.trace-row { background: var(--bg-primary); border: 1px solid var(--border-color); border-radius: 6px; padding: 8px 10px; font-size: 0.78rem; }
	.trace-top { display: flex; justify-content: space-between; margin-bottom: 3px; }
</style>
