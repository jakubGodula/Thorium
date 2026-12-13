<script lang="ts">
	import { onMount } from 'svelte';
	import { soc } from '$lib/soc.svelte';
	import { apiGet, apiPost, type ApiSoftwareRow } from '$lib/api';
	import { toast } from '$lib/toast.svelte';
	import PageHeader from '$lib/components/PageHeader.svelte';
	import FilterBar from '$lib/components/FilterBar.svelte';
	import DataTable, { type TableColumn } from '$lib/components/DataTable.svelte';
	import StatusBadge from '$lib/components/StatusBadge.svelte';

	let managerFilter = $state('All');
	let rows = $state<ApiSoftwareRow[]>([
		{ name: 'openssl', version: '3.2.1-6.el10', manager: 'rpm', hosts: 2, cve_id: 'CVE-2024-5535', cve_severity: 'Medium' },
		{ name: 'systemd', version: '256.4-1', manager: 'rpm', hosts: 2, cve_id: 'None', cve_severity: 'Clean' },
		{ name: 'curl', version: '8.5.0-2ubuntu10', manager: 'dpkg', hosts: 1, cve_id: 'CVE-2024-7264', cve_severity: 'Low' }
	]);

	onMount(async () => {
		const live = await apiGet<ApiSoftwareRow[]>(soc.controlPlaneUrl, '/api/v1/inventory/software');
		if (live && live.length > 0) rows = live;
	});

	async function syncOsv() {
		const res = await apiPost<{ ok: boolean; synced: number }>(
			soc.controlPlaneUrl,
			'/api/v1/inventory/cve-sync'
		);
		if (res) {
			const live = await apiGet<ApiSoftwareRow[]>(soc.controlPlaneUrl, '/api/v1/inventory/software');
			if (live && live.length > 0) rows = live;
			toast.push(`OSV CVE sync complete (${res.synced} advisories matched)`, 'success');
		} else {
			toast.push('OSV CVE sync requires Control Plane online', 'error');
		}
	}

	let filtered = $derived(
		rows.filter((r) => {
			if (managerFilter === 'Vulnerable' && (!r.cve_id || r.cve_id === 'None')) return false;
			if (managerFilter !== 'All' && managerFilter !== 'Vulnerable' && r.manager !== managerFilter.toLowerCase()) return false;
			if (!soc.searchQuery) return true;
			const q = soc.searchQuery.toLowerCase();
			return r.name.toLowerCase().includes(q) || (r.cve_id ?? '').toLowerCase().includes(q);
		})
	);

	const columns: TableColumn[] = [
		{ key: 'name', label: 'Package' },
		{ key: 'ver', label: 'Version' },
		{ key: 'mgr', label: 'Manager', width: '110px' },
		{ key: 'cve', label: 'CVE Advisory', width: '150px' },
		{ key: 'risk', label: 'Risk', width: '100px' },
		{ key: 'hosts', label: 'Hosts', width: '80px' }
	];
</script>

<div class="stack">
	<PageHeader
		title="Software &amp; CVE Inventory"
		subtitle="Aggregated SBOM packages and CVE vulnerability matching across managed endpoints"
	>
		{#snippet actions()}
			<button class="btn btn-primary" onclick={syncOsv}>Sync OSV CVEs</button>
		{/snippet}
	</PageHeader>

	<FilterBar
		options={['All', 'Vulnerable', 'RPM', 'DPKG']}
		bind:selected={managerFilter}
		bind:search={soc.searchQuery}
		searchPlaceholder="Filter package or CVE..."
		countLabel="{filtered.length} packages"
	/>

	<DataTable {columns} rows={filtered} emptyText="No software packages found.">
		{#snippet row(pkg)}
			<td><strong>{pkg.name}</strong></td>
			<td class="mono">{pkg.version}</td>
			<td><StatusBadge value={pkg.manager.toUpperCase()} /></td>
			<td class="mono">{pkg.cve_id ?? 'None'}</td>
			<td><StatusBadge value={pkg.cve_severity ?? 'Clean'} /></td>
			<td class="mono">{pkg.hosts}</td>
		{/snippet}
	</DataTable>
</div>

<style>
	.stack { display: flex; flex-direction: column; gap: 16px; }
</style>
