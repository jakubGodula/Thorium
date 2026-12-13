<script lang="ts">
	import { soc } from '$lib/soc.svelte';
	import { toast } from '$lib/toast.svelte';
	import { auth, PERM } from '$lib/auth.svelte';

	export interface ProcessNode {
		pid: number;
		ppid: number;
		name: string;
	}

	let {
		nodes = [],
		hostname,
		fallbackTitle = 'unknown',
		binaryPath = ''
	}: {
		nodes: ProcessNode[];
		hostname: string;
		fallbackTitle?: string;
		binaryPath?: string;
	} = $props();

	let selectedPid = $state<number | null>(null);

	let displayNodes = $derived.by<ProcessNode[]>(() => {
		if (nodes.length > 0) return nodes;
		return [
			{ pid: 1, ppid: 0, name: 'systemd' },
			{ pid: 4812, ppid: 1, name: binaryPath || fallbackTitle }
		];
	});

	let activeNode = $derived(
		displayNodes.find((n) => n.pid === selectedPid) ?? displayNodes[displayNodes.length - 1] ?? null
	);

	function killNode(node: ProcessNode) {
		soc.sendEndpointCommand(hostname, { type: 'kill_process', pid: node.pid });
		toast.push(`Sent kill_process (PID ${node.pid}) to ${hostname}`, 'info');
	}

	function quarantineBinary() {
		if (!binaryPath) return;
		soc.sendEndpointCommand(hostname, { type: 'quarantine_file', path: binaryPath });
		toast.push(`Sent quarantine_file (${binaryPath}) to ${hostname}`, 'success');
	}
</script>

<div class="ptree-wrap">
	<div class="ptree-chain">
		{#each displayNodes as node, idx}
			{@const isTarget = idx === displayNodes.length - 1}
			{@const isSelected = activeNode?.pid === node.pid}
			{#if idx > 0}
				<div class="connector" aria-hidden="true">
					<span class="line"></span>
					<span class="arrow">▶</span>
				</div>
			{/if}
			<button
				type="button"
				class="pnode"
				class:target={isTarget}
				class:selected={isSelected}
				onclick={() => (selectedPid = node.pid)}
			>
				<div class="pnode-top">
					<span class="pid mono">PID {node.pid}</span>
					<span class="ppid mono">PPID {node.ppid}</span>
				</div>
				<div class="pnode-name mono">{node.name}</div>
				{#if isTarget}
					<span class="tag">TRIGGER</span>
				{/if}
			</button>
		{/each}
	</div>

	{#if activeNode}
		<div class="pnode-bar">
			<div class="pnode-meta mono">
				Selected: <strong>{activeNode.name}</strong> (pid={activeNode.pid}, ppid={activeNode.ppid}) on {hostname}
			</div>
			{#if auth.can(PERM.LIVE_RESPONSE)}
			<div class="pnode-actions">
				{#if activeNode.pid > 1}
					<button type="button" class="btn btn-danger" onclick={() => killNode(activeNode)}>
						Kill PID {activeNode.pid}
					</button>
				{/if}
				{#if binaryPath}
					<button type="button" class="btn btn-primary" onclick={quarantineBinary}>
						Quarantine {binaryPath}
					</button>
				{/if}
			</div>
			{/if}
		</div>
	{/if}
</div>

<style>
	.ptree-wrap {
		display: flex;
		flex-direction: column;
		gap: 10px;
	}
	.ptree-chain {
		display: flex;
		align-items: center;
		gap: 4px;
		overflow-x: auto;
		padding: 6px 2px;
	}
	.connector {
		display: flex;
		align-items: center;
		color: var(--text-secondary);
		flex-shrink: 0;
	}
	.connector .line {
		width: 18px;
		height: 2px;
		background: var(--border-color);
	}
	.connector .arrow {
		font-size: 0.62rem;
		margin-left: -2px;
	}
	.pnode {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 4px;
		min-width: 150px;
		max-width: 240px;
		padding: 9px 11px;
		border-radius: 6px;
		background: var(--bg-secondary);
		border: 1px solid var(--border-color);
		color: var(--text-primary);
		text-align: left;
		cursor: pointer;
		flex-shrink: 0;
	}
	.pnode.target {
		border-color: rgba(239, 68, 68, 0.55);
	}
	.pnode.selected {
		border-color: var(--accent-primary);
		background: var(--bg-tertiary);
	}
	.pnode-top {
		display: flex;
		gap: 8px;
		font-size: 0.68rem;
		color: var(--text-secondary);
	}
	.pnode-name {
		font-size: 0.8rem;
		font-weight: 600;
		word-break: break-all;
	}
	.tag {
		font-size: 0.62rem;
		font-weight: 700;
		padding: 1px 6px;
		border-radius: 4px;
		background: rgba(239, 68, 68, 0.16);
		color: var(--danger);
		letter-spacing: 0.04em;
	}
	.pnode-bar {
		display: flex;
		justify-content: space-between;
		align-items: center;
		flex-wrap: wrap;
		gap: 8px;
		padding: 8px 10px;
		border-radius: 6px;
		background: var(--bg-secondary);
		border: 1px solid var(--border-color);
	}
	.pnode-meta {
		font-size: 0.76rem;
		color: var(--text-secondary);
	}
	.pnode-meta strong {
		color: var(--text-primary);
	}
	.pnode-actions {
		display: flex;
		gap: 8px;
	}
</style>

