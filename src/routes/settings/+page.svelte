<script lang="ts">
	import { agentWs } from '$lib/ws.svelte';
	import { soc } from '$lib/soc.svelte';
	import { toast } from '$lib/toast.svelte';
	import PageHeader from '$lib/components/PageHeader.svelte';
	import StatusBadge from '$lib/components/StatusBadge.svelte';

	let wsUrl = $state(agentWs.endpoint);
	let cpUrl = $state(soc.controlPlaneUrl);

	function handleConnectWs() {
		agentWs.connect(wsUrl);
		toast.push(`Connecting to ${wsUrl}`, 'info');
	}

	async function handleSaveControlPlane() {
		soc.controlPlaneUrl = cpUrl.trim().replace(/\/$/, '');
		await soc.syncFromControlPlane();
		toast.push(
			soc.controlPlaneOnline
				? `Connected to Control Plane (${soc.controlPlaneUrl})`
				: `Control Plane unreachable at ${soc.controlPlaneUrl}`,
			soc.controlPlaneOnline ? 'success' : 'error'
		);
	}
</script>

<div class="stack">
	<PageHeader
		title="Settings"
		subtitle="Control plane endpoint, direct TLS 1.3 agent WebSocket, and connection diagnostics"
	/>

	<section class="panel card">
		<div class="card-head">
			<h2>Control Plane API (thorium-control)</h2>
			<StatusBadge value={soc.controlPlaneOnline ? 'Online' : 'Offline'} />
		</div>
		<div class="row">
			<input type="text" class="mono" bind:value={cpUrl} placeholder="http://127.0.0.1:8080" />
			<button class="btn btn-primary" onclick={handleSaveControlPlane}>Save &amp; Test</button>
		</div>
	</section>

	<section class="panel card">
		<div class="card-head">
			<h2>Direct Agent WebSocket (TLS 1.3 wss://)</h2>
			<StatusBadge value={agentWs.status} />
		</div>
		<div class="row">
			<input type="text" class="mono" bind:value={wsUrl} placeholder="wss://127.0.0.1:9443" />
			<button class="btn btn-primary" onclick={handleConnectWs}>Connect</button>
			<button class="btn" onclick={() => agentWs.disconnect()}>Disconnect</button>
		</div>
		{#if agentWs.lastError}
			<p class="error">{agentWs.lastError}</p>
		{/if}
	</section>
</div>

<style>
	.stack { display: flex; flex-direction: column; gap: 16px; }
	.card { padding: 18px; display: flex; flex-direction: column; gap: 12px; }
	.card-head { display: flex; justify-content: space-between; align-items: center; }
	.card h2 { font-size: 0.95rem; }
	.row { display: flex; gap: 10px; }
	.row input { flex: 1; background: var(--bg-primary); border: 1px solid var(--border-color); color: var(--text-primary); padding: 7px 10px; border-radius: 6px; font-size: 0.82rem; }
	.error { color: var(--danger); font-size: 0.82rem; }
</style>
