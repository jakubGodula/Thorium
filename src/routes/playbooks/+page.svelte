<script lang="ts">
	import { onMount } from 'svelte';
	import { soc } from '$lib/soc.svelte';
	import { apiGet, apiPost } from '$lib/api';
	import { toast } from '$lib/toast.svelte';
	import PageHeader from '$lib/components/PageHeader.svelte';
	import DataTable, { type TableColumn } from '$lib/components/DataTable.svelte';
	import StatusBadge from '$lib/components/StatusBadge.svelte';

	interface PlaybookRow {
		id: string;
		name: string;
		trigger: string;
		action_summary: string;
		enabled: boolean;
	}

	let playbooks = $state<PlaybookRow[]>([
		{ id: 'PB-01', name: 'Auto-Isolate Critical eBPF Block', trigger: 'severity == critical', action_summary: 'Isolate Host (eBPF/WFP/PF)', enabled: false },
		{ id: 'PB-02', name: 'Notify SOC on High/Critical Alert', trigger: 'severity >= high', action_summary: 'Log Audit + Flag Incident', enabled: true }
	]);

	onMount(async () => {
		const live = await apiGet<PlaybookRow[]>(soc.controlPlaneUrl, '/api/v1/playbooks');
		if (live && live.length > 0) playbooks = live;
	});

	async function togglePlaybook(pb: PlaybookRow) {
		pb.enabled = !pb.enabled;
		if (soc.controlPlaneOnline) {
			await apiPost(soc.controlPlaneUrl, `/api/v1/playbooks/${encodeURIComponent(pb.id)}/toggle`);
		}
		toast.push(`${pb.id} ${pb.enabled ? 'activated' : 'paused'}`, 'info');
	}

	const columns: TableColumn[] = [
		{ key: 'id', label: 'ID', width: '90px' },
		{ key: 'name', label: 'Playbook' },
		{ key: 'trigger', label: 'Trigger' },
		{ key: 'action', label: 'Actions' },
		{ key: 'state', label: 'State', width: '110px' }
	];
</script>

<div class="stack">
	<PageHeader
		title="SOAR Response Playbooks"
		subtitle="Automated containment and notification workflows"
	/>

	<DataTable {columns} rows={playbooks}>
		{#snippet row(pb)}
			<td class="mono">{pb.id}</td>
			<td><strong>{pb.name}</strong></td>
			<td class="mono">{pb.trigger}</td>
			<td>{pb.action_summary}</td>
			<td>
				<button class="btn" onclick={() => togglePlaybook(pb)}>
					<StatusBadge value={pb.enabled ? 'Active' : 'Paused'} />
				</button>
			</td>
		{/snippet}
	</DataTable>
</div>

<style>
	.stack { display: flex; flex-direction: column; gap: 16px; }
</style>
