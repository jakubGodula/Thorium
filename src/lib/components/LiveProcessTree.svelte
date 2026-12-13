<script lang="ts">
	import type { LiveTelemetryEvent } from '$lib/ws.svelte';
	import { soc } from '$lib/soc.svelte';
	import { toast } from '$lib/toast.svelte';
	import { auth, PERM } from '$lib/auth.svelte';
	import StatusBadge from '$lib/components/StatusBadge.svelte';

	interface TreeNode {
		key: string;
		hostname: string;
		pid: number;
		ppid: number;
		name: string;
		binaryPath: string;
		ebpfBlocked: boolean;
		eventCount: number;
		lastTimestamp: string;
		events: LiveTelemetryEvent[];
		children: TreeNode[];
	}

	let { events = [] }: { events: LiveTelemetryEvent[] } = $props();
	let selectedKey = $state<string | null>(null);
	let filterText = $state('');
	let showKernelThreads = $state(false);

	function extractProcList(ev: LiveTelemetryEvent): Array<{
		pid: number;
		ppid: number;
		name: string;
		binaryPath: string;
	}> {
		if (Array.isArray(ev.data)) {
			return ev.data
				.filter((item): item is Record<string, unknown> => Boolean(item && typeof item === 'object'))
				.map((d) => {
					const binaryPath = String(d.binary_path ?? d.path ?? d.exe ?? '');
					return {
						pid: Number(d.pid ?? d.process_id ?? 0) || 0,
						ppid: Number(d.ppid ?? d.parent_pid ?? 0) || 0,
						binaryPath,
						name: String(
							d.comm ?? d.name ?? d.process_name ?? (binaryPath ? binaryPath.split('/').pop() : '') ?? ev.event_type
						)
					};
				});
		}
		const d = (ev.data && typeof ev.data === 'object' ? ev.data : {}) as Record<string, unknown>;
		const pid = Number(d.pid ?? d.process_id ?? 0) || 0;
		const ppid = Number(d.ppid ?? d.parent_pid ?? 0) || 0;
		const binaryPath = String(d.binary_path ?? d.path ?? d.exe ?? '');
		const name = String(
			d.comm ?? d.name ?? d.process_name ?? (binaryPath ? binaryPath.split('/').pop() : '') ?? ev.event_type
		);
		return [{ pid, ppid, name, binaryPath }];
	}

	let nodeIndex = $derived.by<{ roots: TreeNode[]; byKey: Map<string, TreeNode> }>(() => {
		const map = new Map<string, TreeNode>();

		for (const ev of events) {
			const host = ev.hostname ?? ev.agent_id ?? 'agent-ws';
			for (const meta of extractProcList(ev)) {
				const pid = meta.pid || Math.abs(hashStr(`${ev.event_type}:${meta.name}`)) % 60000 + 100;
				if (!showKernelThreads && (pid === 2 || meta.ppid === 2)) continue;
				const key = `${host}:${pid}`;
				const existing = map.get(key);
				if (existing) {
					existing.eventCount += 1;
					existing.ebpfBlocked = existing.ebpfBlocked || ev.ebpf_active;
					if (existing.events.length < 25) existing.events.push(ev);
					if (ev.timestamp > existing.lastTimestamp) existing.lastTimestamp = ev.timestamp;
				} else {
					map.set(key, {
						key,
						hostname: host,
						pid,
						ppid: meta.ppid,
						name: meta.name,
						binaryPath: meta.binaryPath,
						ebpfBlocked: ev.ebpf_active,
						eventCount: 1,
						lastTimestamp: ev.timestamp,
						events: [ev],
						children: []
					});
				}
			}
		}

		const roots: TreeNode[] = [];
		for (const node of map.values()) {
			const parentKey = `${node.hostname}:${node.ppid}`;
			const parent = node.ppid > 0 && node.ppid !== node.pid ? map.get(parentKey) : undefined;
			if (parent) {
				parent.children.push(node);
			} else {
				roots.push(node);
			}
		}

		const sortNodes = (list: TreeNode[]) => {
			list.sort((a, b) => a.pid - b.pid);
			for (const n of list) sortNodes(n.children);
		};
		sortNodes(roots);
		return { roots, byKey: map };
	});

	let flatNodes = $derived.by<Array<{ node: TreeNode; depth: number }>>(() => {
		const out: Array<{ node: TreeNode; depth: number }> = [];
		const walk = (list: TreeNode[], depth: number) => {
			for (const n of list) {
				out.push({ node: n, depth });
				walk(n.children, depth + 1);
			}
		};
		walk(nodeIndex.roots, 0);
		const q = filterText.trim().toLowerCase();
		if (!q) return out;
		return out.filter(
			({ node }) =>
				node.name.toLowerCase().includes(q) ||
				String(node.pid).includes(q) ||
				node.hostname.toLowerCase().includes(q)
		);
	});

	let selectedNode = $derived(
		(selectedKey ? nodeIndex.byKey.get(selectedKey) : undefined) ?? flatNodes[0]?.node ?? null
	);

	// Walk up ppid -> parent to build the "Invoked By" ancestor chain
	let ancestors = $derived.by<TreeNode[]>(() => {
		if (!selectedNode) return [];
		const chain: TreeNode[] = [];
		const visited = new Set<string>([selectedNode.key]);
		let curr: TreeNode | undefined = selectedNode;
		while (curr && curr.ppid > 0) {
			const pKey = `${curr.hostname}:${curr.ppid}`;
			if (visited.has(pKey)) break;
			const parent = nodeIndex.byKey.get(pKey);
			if (!parent) break;
			visited.add(pKey);
			chain.unshift(parent);
			curr = parent;
		}
		return chain;
	});

	function hashStr(s: string): number {
		let h = 0;
		for (let i = 0; i < s.length; i++) h = (h * 31 + s.charCodeAt(i)) | 0;
		return h;
	}
</script>

<div class="lpt-wrap">
	<div class="lpt-toolbar">
		<input
			type="text"
			class="lpt-search mono"
			bind:value={filterText}
			placeholder="Filter process name, PID, or host..."
		/>
		<label class="lpt-toggle">
			<input type="checkbox" bind:checked={showKernelThreads} />
			<span>Show kernel threads (PID 2)</span>
		</label>
		<span class="mono muted">{flatNodes.length} processes</span>
	</div>

	{#if flatNodes.length === 0}
		<div class="lpt-empty">
			No matching processes in the live WebSocket stream yet.
		</div>
	{:else}
		<div class="lpt-grid">
			<div class="lpt-tree">
				{#each flatNodes as { node, depth }}
					<button
						type="button"
						class="lpt-row"
						class:active={selectedNode?.key === node.key}
						style="padding-left: {12 + depth * 20}px"
						onclick={() => (selectedKey = node.key)}
					>
						{#if depth > 0}
							<span class="branch mono">└─</span>
						{/if}
						<span class="mono pid-pill">PID {node.pid}</span>
						<span class="mono proc-name">{node.name}</span>
						{#if node.children.length > 0}
							<span class="mono child-badge">+{node.children.length}</span>
						{/if}
						<span class="spacer"></span>
						<span class="mono count-pill">{node.hostname}</span>
						{#if node.ebpfBlocked}
							<StatusBadge value="eBPF Block" />
						{/if}
					</button>
				{/each}
			</div>

			{#if selectedNode}
				<div class="lpt-detail">
					<div class="detail-top">
						<div>
							<div class="mono detail-title">{selectedNode.name}</div>
							<div class="mono muted detail-sub">
								{selectedNode.hostname} · PID {selectedNode.pid} · PPID {selectedNode.ppid}
							</div>
						</div>
						{#if auth.can(PERM.LIVE_RESPONSE)}
						<div class="detail-actions">
							{#if selectedNode.pid > 1}
								<button
									type="button"
									class="btn btn-danger"
									onclick={() => {
										soc.sendEndpointCommand(selectedNode!.hostname, {
											type: 'kill_process',
											pid: selectedNode!.pid
										});
										toast.push(
											`Sent kill_process (PID ${selectedNode!.pid}) to ${selectedNode!.hostname}`,
											'info'
										);
									}}
								>
									Kill PID
								</button>
							{/if}
							{#if selectedNode.binaryPath}
								<button
									type="button"
									class="btn btn-primary"
									onclick={() => {
										soc.sendEndpointCommand(selectedNode!.hostname, {
											type: 'quarantine_file',
											path: selectedNode!.binaryPath
										});
										toast.push(`Sent quarantine_file for ${selectedNode!.binaryPath}`, 'success');
									}}
								>
									Quarantine
								</button>
							{/if}
						</div>
						{/if}
					</div>

					<div class="rel-box">
						<div class="rel-label">Invoked By (Parent Chain)</div>
						{#if ancestors.length > 0}
							<div class="rel-chain">
								{#each ancestors as anc, idx}
									{#if idx > 0}<span class="muted">→</span>{/if}
									<button type="button" class="rel-pill mono" onclick={() => (selectedKey = anc.key)}>
										{anc.name} ({anc.pid})
									</button>
								{/each}
								<span class="muted">→</span>
								<span class="rel-current mono">{selectedNode.name} ({selectedNode.pid})</span>
							</div>
						{:else if selectedNode.ppid > 0}
							<div class="mono muted">Parent PID {selectedNode.ppid} (not in current stream window)</div>
						{:else}
							<div class="mono muted">Root process (PID {selectedNode.pid})</div>
						{/if}
					</div>

					<div class="rel-box">
						<div class="rel-label">Invoked / Spawned Children ({selectedNode.children.length})</div>
						{#if selectedNode.children.length > 0}
							<div class="rel-chain">
								{#each selectedNode.children as child}
									<button type="button" class="rel-pill mono" onclick={() => (selectedKey = child.key)}>
										{child.name} ({child.pid})
									</button>
								{/each}
							</div>
						{:else}
							<div class="mono muted">No child processes spawned by this process.</div>
						{/if}
					</div>

					<div class="ev-list">
						{#each selectedNode.events.slice(0, 12) as ev}
							{@const d = (ev.data && typeof ev.data === 'object' && !Array.isArray(ev.data) ? ev.data : {}) as Record<string, unknown>}
							<div class="ev-item">
								<div class="ev-meta mono">
									<span><StatusBadge value={ev.category ?? (ev.ebpf_active ? 'eBPF Block' : 'Process')} /> {ev.event_type}</span>
									<span class="muted">{ev.timestamp.replace('T', ' ').slice(0, 19)}</span>
								</div>
								<pre class="ev-json mono">{typeof d.summary === 'string' ? d.summary : JSON.stringify(ev.data)}</pre>
							</div>
						{/each}
					</div>
				</div>
			{/if}
		</div>
	{/if}
</div>

<style>
	.lpt-wrap {
		background: var(--bg-secondary);
		border: 1px solid var(--border-color);
		border-radius: 8px;
		padding: 14px;
		display: flex;
		flex-direction: column;
		gap: 12px;
	}
	.lpt-toolbar {
		display: flex;
		align-items: center;
		gap: 12px;
		flex-wrap: wrap;
	}
	.lpt-search {
		flex: 1;
		min-width: 220px;
		background: var(--bg-primary);
		border: 1px solid var(--border-color);
		color: var(--text-primary);
		padding: 6px 10px;
		border-radius: 6px;
		font-size: 0.8rem;
	}
	.lpt-toggle {
		display: flex;
		align-items: center;
		gap: 6px;
		font-size: 0.78rem;
		color: var(--text-secondary);
		cursor: pointer;
	}
	.lpt-empty {
		padding: 28px;
		text-align: center;
		color: var(--text-secondary);
		font-size: 0.84rem;
	}
	.lpt-grid {
		display: grid;
		grid-template-columns: 1.1fr 1fr;
		gap: 14px;
	}
	.lpt-tree {
		display: flex;
		flex-direction: column;
		gap: 4px;
		max-height: 480px;
		overflow-y: auto;
	}
	.lpt-row {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 7px 10px;
		border-radius: 6px;
		background: var(--bg-primary);
		border: 1px solid var(--border-color);
		color: var(--text-primary);
		font-size: 0.8rem;
		text-align: left;
		cursor: pointer;
	}
	.lpt-row.active {
		border-color: var(--accent-primary);
		background: var(--bg-tertiary);
	}
	.branch { color: var(--text-secondary); }
	.pid-pill {
		font-size: 0.7rem;
		padding: 1px 6px;
		border-radius: 4px;
		background: var(--bg-secondary);
		border: 1px solid var(--border-color);
		color: var(--accent-primary);
	}
	.child-badge {
		font-size: 0.68rem;
		padding: 1px 5px;
		border-radius: 4px;
		background: rgba(59, 130, 246, 0.14);
		color: var(--accent-primary);
	}
	.proc-name { font-weight: 600; }
	.muted { color: var(--text-secondary); font-size: 0.74rem; }
	.spacer { flex: 1; }
	.count-pill { font-size: 0.7rem; color: var(--text-secondary); }
	.lpt-detail {
		background: var(--bg-primary);
		border: 1px solid var(--border-color);
		border-radius: 6px;
		padding: 12px;
		display: flex;
		flex-direction: column;
		gap: 10px;
		max-height: 480px;
		overflow-y: auto;
	}
	.detail-top {
		display: flex;
		justify-content: space-between;
		align-items: flex-start;
		gap: 10px;
	}
	.detail-title { font-weight: 600; font-size: 0.92rem; }
	.detail-sub { margin-top: 2px; }
	.detail-actions { display: flex; gap: 6px; }
	.rel-box {
		background: var(--bg-secondary);
		border: 1px solid var(--border-color);
		border-radius: 6px;
		padding: 8px 10px;
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	.rel-label {
		font-size: 0.68rem;
		text-transform: uppercase;
		font-weight: 600;
		color: var(--text-secondary);
	}
	.rel-chain {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 6px;
	}
	.rel-pill {
		font-size: 0.74rem;
		padding: 3px 8px;
		border-radius: 5px;
		background: var(--bg-primary);
		border: 1px solid var(--border-color);
		color: var(--accent-primary);
		cursor: pointer;
	}
	.rel-pill:hover { border-color: var(--accent-primary); }
	.rel-current {
		font-size: 0.74rem;
		font-weight: 600;
		color: var(--text-primary);
	}
	.ev-list { display: flex; flex-direction: column; gap: 6px; }
	.ev-item {
		background: var(--bg-secondary);
		border: 1px solid var(--border-color);
		border-radius: 6px;
		padding: 8px;
	}
	.ev-meta {
		display: flex;
		justify-content: space-between;
		font-size: 0.72rem;
		margin-bottom: 4px;
	}
	.ev-json {
		margin: 0;
		font-size: 0.72rem;
		color: var(--text-secondary);
		white-space: pre-wrap;
		word-break: break-all;
	}
</style>
