<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { soc } from '$lib/soc.svelte';
	import { apiGet, apiPost } from '$lib/api';
	import { toast } from '$lib/toast.svelte';
	import PageHeader from '$lib/components/PageHeader.svelte';
	import StatusBadge from '$lib/components/StatusBadge.svelte';
	import ProcessTree from '$lib/components/ProcessTree.svelte';

	interface CaseLogEntry {
		timestamp_unix: number;
		actor: string;
		kind: string;
		message: string;
	}

	interface ProcessNode {
		pid: number;
		ppid: number;
		name: string;
	}

	let selectedId = $state<string | null>(null);
	let remoteTrace = $state<CaseLogEntry[]>([]);
	let lineage = $state<ProcessNode[]>([]);
	let noteInput = $state('');

	onMount(() => {
		const idParam = page.url.searchParams.get('id');
		if (idParam) selectedId = idParam;
	});

	let openIncidents = $derived(soc.alerts.filter((a) => a.status !== 'Resolved'));
	let selected = $derived(
		soc.alerts.find((a) => a.id === selectedId) ?? openIncidents[0] ?? soc.alerts[0] ?? null
	);

	async function loadTrace(caseId: string) {
		if (!soc.controlPlaneOnline) {
			remoteTrace = [];
			lineage = [];
			return;
		}
		const [traceRes, linRes] = await Promise.all([
			apiGet<CaseLogEntry[]>(soc.controlPlaneUrl, `/api/v1/cases/${encodeURIComponent(caseId)}/trace`),
			apiGet<ProcessNode[]>(soc.controlPlaneUrl, `/api/v1/cases/${encodeURIComponent(caseId)}/lineage`)
		]);
		if (traceRes) remoteTrace = traceRes;
		if (linRes) lineage = linRes;
	}

	$effect(() => {
		if (selected?.id) {
			void loadTrace(selected.id);
		}
	});

	let localFallbackTrace = $derived.by<CaseLogEntry[]>(() => {
		if (!selected) return [];
		const out: CaseLogEntry[] = [
			{
				timestamp_unix: Math.floor(Date.now() / 1000) - 60,
				actor: selected.hostname,
				kind: 'detection',
				message: `${selected.title} (${selected.action}) on ${selected.binaryPath ?? '/usr/bin/unknown'}`
			}
		];
		for (const log of soc.siemLogs.filter((l) => l.hostname === selected!.hostname).slice(0, 5)) {
			out.push({
				timestamp_unix: Math.floor(Date.now() / 1000) - 30,
				actor: log.hostname,
				kind: 'telemetry',
				message: `[${log.event}] ${log.detail}`
			});
		}
		for (const zk of soc.zkProofs.filter((z) => z.hostname === selected!.hostname).slice(0, 3)) {
			out.push({
				timestamp_unix: Math.floor(Date.now() / 1000) - 10,
				actor: zk.proverEndpoint,
				kind: 'zk_proof',
				message: `zkVM proof ${zk.status} (curve=${zk.curveId}, sha256=${zk.binarySha256Hex.slice(0, 16)}...)`
			});
		}
		return out;
	});

	let activeTrace = $derived(remoteTrace.length > 0 ? remoteTrace : localFallbackTrace);

	async function addNote() {
		if (!selected || !noteInput.trim()) return;
		const msg = noteInput.trim();
		noteInput = '';
		if (soc.controlPlaneOnline) {
			await apiPost(soc.controlPlaneUrl, `/api/v1/cases/${encodeURIComponent(selected.id)}/notes`, {
				actor: 'soc-analyst',
				message: msg
			});
			await loadTrace(selected.id);
		} else {
			remoteTrace = [
				...activeTrace,
				{
					timestamp_unix: Math.floor(Date.now() / 1000),
					actor: 'soc-analyst',
					kind: 'analyst_note',
					message: msg
				}
			];
		}
		toast.push('Investigation note added to case trace', 'success');
	}
</script>

<div class="stack">
	<PageHeader
		title="Incidents &amp; Case Workbench"
		subtitle="Correlated detections, process execution lineage, and per-case investigation log traces"
	/>

	<div class="split-grid">
		<section class="panel list-panel">
			<div class="panel-head">Cases ({soc.alerts.length})</div>
			<div class="case-list">
				{#each soc.alerts as item}
					<button
						class="case-item"
						class:active={selected?.id === item.id}
						onclick={() => (selectedId = item.id)}
					>
						<div class="case-top">
							<StatusBadge value={item.severity} />
							<StatusBadge value={item.status} />
						</div>
						<div class="case-title">{item.title}</div>
						<div class="case-meta mono">{item.hostname} · {item.mitre} · {item.timestamp}</div>
					</button>
				{/each}
			</div>
		</section>

		<section class="panel detail-panel">
			{#if selected}
				<div class="detail-head">
					<div>
						<StatusBadge value={selected.severity} />
						<h2>{selected.title}</h2>
						<p class="muted">
							Case <code class="mono">{selected.id}</code> · Host:
							<strong class="mono">{selected.hostname}</strong> ({selected.sourceIp}) · {selected.mitre}
						</p>
					</div>
					<div class="actions">
						<button
							class="btn"
							onclick={async () => {
								soc.setAlertStatus(selected!.id, 'Investigating');
								toast.push(`Case ${selected!.id} marked Investigating`, 'info');
								setTimeout(() => void loadTrace(selected!.id), 300);
							}}
						>
							Investigate
						</button>
						<button
							class="btn btn-primary"
							onclick={async () => {
								soc.setAlertStatus(selected!.id, 'Resolved');
								toast.push(`Case ${selected!.id} resolved`, 'success');
								setTimeout(() => void loadTrace(selected!.id), 300);
							}}
						>
							Resolve Case
						</button>
					</div>
				</div>

				<div class="lineage-box">
					<div class="box-label">Interactive Process Execution Lineage (ppid → pid)</div>
					<ProcessTree
						nodes={lineage}
						hostname={selected.hostname}
						fallbackTitle={selected.title}
						binaryPath={selected.binaryPath ?? ''}
					/>
				</div>

				<div class="meta-grid">
					<div><span>SHA-256</span><code class="mono">{selected.binarySha256}</code></div>
					<div><span>zkVM Proof</span><StatusBadge value={selected.zkStatus} /></div>
				</div>

				<div class="trace-box">
					<div class="trace-head">
						<span class="box-label">Case Investigation Log Trace ({activeTrace.length})</span>
						<button class="btn" onclick={() => void loadTrace(selected!.id)}>Refresh Trace</button>
					</div>

					<div class="trace-entries">
						{#each activeTrace as entry}
							<div class="trace-entry">
								<div class="entry-top">
									<StatusBadge value={entry.kind} />
									<span class="mono muted">{entry.actor}</span>
									<span class="mono muted">
										{new Date(entry.timestamp_unix * 1000).toISOString().replace('T', ' ').slice(0, 19)}
									</span>
								</div>
								<div class="entry-msg mono">{entry.message}</div>
							</div>
						{/each}
					</div>

					<div class="note-form">
						<input
							type="text"
							bind:value={noteInput}
							placeholder="Add investigation note to case log..."
							onkeydown={(e) => e.key === 'Enter' && void addNote()}
						/>
						<button class="btn btn-primary" onclick={() => void addNote()}>Add Note</button>
					</div>
				</div>
			{:else}
				<p class="muted">No active incidents.</p>
			{/if}
		</section>
	</div>
</div>

<style>
	.stack { display: flex; flex-direction: column; gap: 16px; }
	.muted { color: var(--text-secondary); font-size: 0.82rem; }
	.split-grid { display: grid; grid-template-columns: 360px 1fr; gap: 16px; }
	.list-panel, .detail-panel { padding: 16px; display: flex; flex-direction: column; gap: 12px; }
	.panel-head { font-size: 0.78rem; font-weight: 600; text-transform: uppercase; color: var(--text-secondary); }
	.case-list { display: flex; flex-direction: column; gap: 6px; }
	.case-item { text-align: left; background: var(--bg-primary); border: 1px solid var(--border-color); border-radius: 6px; padding: 10px 12px; color: var(--text-primary); }
	.case-item.active { border-color: var(--accent-primary); background: var(--bg-tertiary); }
	.case-top { display: flex; justify-content: space-between; margin-bottom: 6px; }
	.case-title { font-weight: 500; font-size: 0.86rem; }
	.case-meta { color: var(--text-secondary); font-size: 0.72rem; margin-top: 4px; }
	.detail-head { display: flex; justify-content: space-between; align-items: flex-start; gap: 12px; }
	.detail-head h2 { font-size: 1.05rem; margin-top: 6px; }
	.actions { display: flex; gap: 8px; }
	.lineage-box, .trace-box { background: var(--bg-primary); border: 1px solid var(--border-color); border-radius: 6px; padding: 12px; display: flex; flex-direction: column; gap: 10px; }
	.box-label { font-size: 0.72rem; color: var(--text-secondary); text-transform: uppercase; font-weight: 600; }
	.meta-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; font-size: 0.8rem; }
	.meta-grid span { display: block; color: var(--text-secondary); font-size: 0.72rem; margin-bottom: 4px; text-transform: uppercase; }
	.trace-head { display: flex; justify-content: space-between; align-items: center; }
	.trace-entries { display: flex; flex-direction: column; gap: 8px; max-height: 300px; overflow-y: auto; }
	.trace-entry { background: var(--bg-secondary); border: 1px solid var(--border-color); border-radius: 6px; padding: 8px 10px; display: flex; flex-direction: column; gap: 4px; }
	.entry-top { display: flex; align-items: center; gap: 10px; font-size: 0.74rem; }
	.entry-msg { font-size: 0.78rem; word-break: break-word; }
	.note-form { display: flex; gap: 8px; }
	.note-form input { flex: 1; background: var(--bg-secondary); border: 1px solid var(--border-color); border-radius: 6px; padding: 7px 10px; color: var(--text-primary); font-size: 0.82rem; }
</style>
