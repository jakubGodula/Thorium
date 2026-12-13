<script lang="ts">
	import { onMount } from 'svelte';
	import { soc } from '$lib/soc.svelte';
	import { apiGet, apiPost, type ApiDetectorRule } from '$lib/api';
	import { toast } from '$lib/toast.svelte';
	import PageHeader from '$lib/components/PageHeader.svelte';
	import DataTable, { type TableColumn } from '$lib/components/DataTable.svelte';
	import StatusBadge from '$lib/components/StatusBadge.svelte';

	let rules = $state<ApiDetectorRule[]>([
		{ id: 'THOR-001', name: 'Unsigned Binary Execution in /tmp', description: '', mitre: 'T1059.004', engine: 'eBPF LSM', severity: 'critical', enabled: true },
		{ id: 'THOR-002', name: 'Reverse Shell Socket Spawn', description: '', mitre: 'T1059', engine: 'Behavioral', severity: 'high', enabled: true },
		{ id: 'THOR-003', name: 'SSH Authentication Failure Spike', description: '', mitre: 'T1110', engine: 'SIEM Window', severity: 'medium', enabled: true },
		{ id: 'THOR-004', name: 'eBPF LSM Mandatory Execution Denial', description: '', mitre: 'T1204', engine: 'eBPF LSM', severity: 'critical', enabled: true }
	]);

	onMount(async () => {
		const live = await apiGet<ApiDetectorRule[]>(soc.controlPlaneUrl, '/api/v1/detectors');
		if (live && live.length > 0) rules = live;
	});

	async function toggleRule(rule: ApiDetectorRule) {
		rule.enabled = !rule.enabled;
		if (soc.controlPlaneOnline) {
			await apiPost(soc.controlPlaneUrl, `/api/v1/detectors/${encodeURIComponent(rule.id)}/toggle`);
		}
		toast.push(`${rule.id} ${rule.enabled ? 'enabled' : 'disabled'}`, 'info');
	}

	const columns: TableColumn[] = [
		{ key: 'id', label: 'Rule ID', width: '110px' },
		{ key: 'name', label: 'Rule Name' },
		{ key: 'mitre', label: 'MITRE', width: '110px' },
		{ key: 'engine', label: 'Engine', width: '130px' },
		{ key: 'sev', label: 'Severity', width: '100px' },
		{ key: 'state', label: 'State', width: '110px' }
	];
</script>

<div class="stack">
	<PageHeader
		title="Detection &amp; Correlation Rules"
		subtitle="Live rules evaluated by thorium-control on incoming telemetry"
	/>

	<DataTable {columns} rows={rules}>
		{#snippet row(rule)}
			<td class="mono">{rule.id}</td>
			<td><strong>{rule.name}</strong></td>
			<td class="mono">{rule.mitre}</td>
			<td>{rule.engine}</td>
			<td><StatusBadge value={rule.severity} /></td>
			<td>
				<button class="btn" onclick={() => toggleRule(rule)}>
					<StatusBadge value={rule.enabled ? 'Enabled' : 'Paused'} />
				</button>
			</td>
		{/snippet}
	</DataTable>
</div>

<style>
	.stack { display: flex; flex-direction: column; gap: 16px; }
</style>
