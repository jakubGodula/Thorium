<script lang="ts">
	import { onMount } from 'svelte';
	import { soc } from '$lib/soc.svelte';
	import { apiGet, type ApiComplianceRow } from '$lib/api';
	import PageHeader from '$lib/components/PageHeader.svelte';
	import KpiRow, { type KpiItem } from '$lib/components/KpiRow.svelte';
	import DataTable, { type TableColumn } from '$lib/components/DataTable.svelte';
	import StatusBadge from '$lib/components/StatusBadge.svelte';

	let checks = $state<ApiComplianceRow[]>([
		{ control: 'Linux eBPF LSM + IMA Active', framework: 'CIS / Thorium Hardening', passing: 2, total: 3 },
		{ control: 'TLS 1.3 Agent Transport Certificate', framework: 'SOC 2 / NIS2', passing: 3, total: 3 },
		{ control: 'IMA Measurement Policy (tcb)', framework: 'Kernel Integrity', passing: 2, total: 3 }
	]);

	onMount(async () => {
		const live = await apiGet<ApiComplianceRow[]>(soc.controlPlaneUrl, '/api/v1/compliance');
		if (live && live.length > 0) checks = live;
	});

	let kpis = $derived<KpiItem[]>([
		{ label: 'Controls Tracked', value: checks.length },
		{ label: 'Fully Compliant', value: checks.filter((c) => c.passing === c.total).length, tone: 'success' },
		{ label: 'Needs Attention', value: checks.filter((c) => c.passing < c.total).length, tone: 'warning' }
	]);

	const columns: TableColumn[] = [
		{ key: 'control', label: 'Control' },
		{ key: 'framework', label: 'Framework', width: '210px' },
		{ key: 'coverage', label: 'Endpoints', width: '130px' },
		{ key: 'status', label: 'Status', width: '120px' }
	];
</script>

<div class="stack">
	<PageHeader
		title="Posture &amp; Compliance"
		subtitle="Fleet kernel hardening, transport security, and audit readiness"
	/>

	<KpiRow items={kpis} />

	<DataTable {columns} rows={checks}>
		{#snippet row(c)}
			<td><strong>{c.control}</strong></td>
			<td class="muted">{c.framework}</td>
			<td class="mono">{c.passing} / {c.total}</td>
			<td><StatusBadge value={c.passing === c.total ? 'Compliant' : 'Pending'} /></td>
		{/snippet}
	</DataTable>
</div>

<style>
	.stack { display: flex; flex-direction: column; gap: 16px; }
	.muted { color: var(--text-secondary); }
</style>
