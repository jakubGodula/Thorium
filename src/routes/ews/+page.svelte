<script lang="ts">
	import { onMount } from 'svelte';
	import { soc } from '$lib/soc.svelte';
	import { apiGet, apiPost } from '$lib/api';
	import { toast } from '$lib/toast.svelte';
	import { auth, PERM } from '$lib/auth.svelte';
	import PageHeader from '$lib/components/PageHeader.svelte';
	import DataTable, { type TableColumn } from '$lib/components/DataTable.svelte';
	import StatusBadge from '$lib/components/StatusBadge.svelte';

	interface EwsAdvisory {
		id: string;
		created_unix: number;
		updated_unix: number;
		epoch_day: number;
		title: string;
		summary: string;
		binary_sha256: string;
		mitre: string;
		severity: string;
		tlp: string;
		confidence: number;
		response_tier: string;
		status: string;
		zk_verified: boolean;
		affected_host_count: number;
		affected_org_count: number;
		trigger_rule_ids: string[];
		affected_cves: string[];
		recommended_action: string;
		immunized_hosts: string[];
		detection_to_advisory_ms: number;
	}

	interface ThreatScoreFactor {
		code: string;
		weight: number;
		summary: string;
	}

	interface PreIncidentWarning {
		id: string;
		timestamp_unix: number;
		hostname: string;
		binary_path: string;
		binary_sha256: string;
		pid: number;
		ppid: number;
		score: number;
		severity: string;
		model: string;
		summary: string;
		factors: ThreatScoreFactor[];
	}

	interface HostTrustScore {
		hostname: string;
		org_id: string;
		score: number;
		threshold: number;
		action: string;
		ebpf_active: boolean;
		posture_pass_pct: number;
		critical_cves: number;
		open_alerts: number;
		open_warnings: number;
		factors: string[];
	}

	interface ZtaTrustResponse {
		threshold: number;
		auto_enforce: boolean;
		hosts: HostTrustScore[];
	}

	interface TwinPredictedImpact {
		hostname: string;
		binary_path: string;
		reason: string;
		predicted_action: string;
	}

	interface TwinSimulationResult {
		events_replayed: number;
		hosts_evaluated: number;
		predicted_alerts: number;
		predicted_blocks: number;
		predicted_isolations: number;
		estimated_false_positives: number;
		replay_duration_ms: number;
		impacts: TwinPredictedImpact[];
	}

	interface EwsResponse {
		advisories: EwsAdvisory[];
		response_tier: string;
		active_hash_count: number;
	}

	let advisories = $state<EwsAdvisory[]>([]);
	let warnings = $state<PreIncidentWarning[]>([]);
	let trustHosts = $state<HostTrustScore[]>([]);
	let ztaThreshold = $state(50);
	let ztaAutoEnforce = $state(false);
	let twinResult = $state<TwinSimulationResult | null>(null);
	let twinRunning = $state(false);
	let twinCandidateHash = $state('');
	let responseTier = $state('auto_block_verified');
	let activeHashCount = $state(0);
	let loading = $state(false);
	let selectedExport = $state<{ title: string; filename: string; json: string } | null>(null);
	let showStixImport = $state(false);
	let stixImportText = $state('');
	let importingStix = $state(false);

	let avgLatencyMs = $derived(
		advisories.length > 0
			? Math.round(
					advisories.reduce((acc, a) => acc + (a.detection_to_advisory_ms || 0), 0) /
						advisories.length
				)
			: 0
	);

	let totalImmunized = $derived(
		new Set(advisories.flatMap((a) => a.immunized_hosts || [])).size
	);

	async function loadEws() {
		loading = true;
		const [res, warnRes, ztaRes] = await Promise.all([
			apiGet<EwsResponse>(soc.controlPlaneUrl, '/api/v1/ews/advisories'),
			apiGet<PreIncidentWarning[]>(soc.controlPlaneUrl, '/api/v1/ews/warnings'),
			apiGet<ZtaTrustResponse>(soc.controlPlaneUrl, '/api/v1/zta/trust')
		]);
		if (res) {
			advisories = res.advisories ?? [];
			responseTier = res.response_tier ?? 'auto_block_verified';
			activeHashCount = res.active_hash_count ?? 0;
		}
		if (warnRes) {
			warnings = warnRes;
		}
		if (ztaRes) {
			trustHosts = ztaRes.hosts ?? [];
			ztaThreshold = ztaRes.threshold ?? 50;
			ztaAutoEnforce = Boolean(ztaRes.auto_enforce);
		}
		loading = false;
	}

	async function saveZtaPolicy() {
		const res = await apiPost<{ ok: boolean }>(soc.controlPlaneUrl, '/api/v1/zta/policy', {
			threshold: ztaThreshold,
			auto_enforce: ztaAutoEnforce
		});
		if (res?.ok) {
			toast.push(
				`ZTA policy updated (threshold=${ztaThreshold}, auto_enforce=${ztaAutoEnforce})`,
				'info'
			);
			await loadEws();
		}
	}

	async function runTwinDryRun(candidateHash?: string) {
		twinRunning = true;
		const hashes = candidateHash
			? [candidateHash]
			: twinCandidateHash.trim()
				? [twinCandidateHash.trim()]
				: [];
		const res = await apiPost<TwinSimulationResult>(soc.controlPlaneUrl, '/api/v1/twin/simulate', {
			candidate_ban_hashes: hashes,
			candidate_rules: [],
			candidate_zta_threshold: ztaThreshold,
			max_events: 5000
		});
		if (res) {
			twinResult = res;
			toast.push(
				`Digital Twin replayed ${res.events_replayed} event(s) in ${res.replay_duration_ms} ms`,
				'info'
			);
		}
		twinRunning = false;
	}

	async function updatePolicy(tier: string) {
		responseTier = tier;
		const res = await apiPost<{ ok: boolean }>(soc.controlPlaneUrl, '/api/v1/ews/policy', {
			response_tier: tier
		});
		if (res?.ok) {
			toast.push(`EWS policy tier set to ${tier}`, 'info');
		}
	}

	async function broadcastAdvisory(adv: EwsAdvisory) {
		const res = await apiPost<{ ok: boolean; count: number }>(
			soc.controlPlaneUrl,
			`/api/v1/ews/advisories/${encodeURIComponent(adv.id)}/broadcast`,
			{}
		);
		if (res?.ok) {
			toast.push(`Pre-emptive eBPF BanHash broadcast to ${res.count} host(s)`, 'info');
			await loadEws();
		}
	}

	async function inspectStix(adv: EwsAdvisory) {
		const bundle = await apiGet<Record<string, unknown>>(
			soc.controlPlaneUrl,
			`/api/v1/ews/advisories/${encodeURIComponent(adv.id)}/stix`
		);
		if (bundle) {
			selectedExport = {
				title: `STIX 2.1 Bundle — ${adv.id}`,
				filename: `${adv.id}-stix-2.1.json`,
				json: JSON.stringify(bundle, null, 2)
			};
		}
	}

	async function inspectNis2(adv: EwsAdvisory) {
		const report = await apiGet<Record<string, unknown>>(
			soc.controlPlaneUrl,
			`/api/v1/ews/advisories/${encodeURIComponent(adv.id)}/nis2`
		);
		if (report) {
			selectedExport = {
				title: `NIS2 Art. 23(4)(a) 24h Early Warning — ${adv.id}`,
				filename: `NIS2-${adv.id}.json`,
				json: JSON.stringify(report, null, 2)
			};
		}
	}

	async function exportCycloneDx() {
		const bom = await apiGet<Record<string, unknown>>(
			soc.controlPlaneUrl,
			'/api/v1/inventory/sbom'
		);
		if (bom) {
			selectedExport = {
				title: 'CycloneDX 1.5 Fleet SBOM',
				filename: 'thorium-fleet-cyclonedx-1.5.json',
				json: JSON.stringify(bom, null, 2)
			};
		}
	}

	async function submitStixImport() {
		importingStix = true;
		try {
			const parsed = JSON.parse(stixImportText);
			const res = await apiPost<{ ok: boolean; imported: number }>(
				soc.controlPlaneUrl,
				'/api/v1/stix/import',
				parsed
			);
			if (res?.ok) {
				toast.push(`Imported ${res.imported} STIX 2.1 indicator(s)`, 'info');
				stixImportText = '';
				showStixImport = false;
				await loadEws();
			}
		} catch {
			toast.push('Invalid STIX 2.1 JSON bundle', 'error');
		} finally {
			importingStix = false;
		}
	}

	function downloadExport() {
		if (!selectedExport) return;
		const blob = new Blob([selectedExport.json], { type: 'application/json' });
		const url = URL.createObjectURL(blob);
		const a = document.createElement('a');
		a.href = url;
		a.download = selectedExport.filename;
		a.click();
		URL.revokeObjectURL(url);
	}

	onMount(() => {
		void loadEws();
		const t = setInterval(() => void loadEws(), 4000);
		return () => clearInterval(t);
	});

	const columns: TableColumn[] = [
		{ key: 'id', label: 'Advisory', width: '160px' },
		{ key: 'title', label: 'Threat & Summary' },
		{ key: 'scope', label: 'Cross-Org Scope', width: '145px' },
		{ key: 'tlp', label: 'TLP / zkVM', width: '130px' },
		{ key: 'latency', label: 'Confidence / Latency', width: '145px' },
		{ key: 'status', label: 'Status', width: '115px' },
		{ key: 'actions', label: 'Actions', width: '190px' }
	];
	const warningColumns: TableColumn[] = [
		{ key: 'score', label: 'Risk Score', width: '120px' },
		{ key: 'host', label: 'Host & Process', width: '210px' },
		{ key: 'factors', label: 'Explainable Contributing Factors' },
		{ key: 'model', label: 'Scorer', width: '170px' }
	];
	const trustColumns: TableColumn[] = [
		{ key: 'host', label: 'Endpoint', width: '180px' },
		{ key: 'score', label: 'ZTA Trust Score', width: '140px' },
		{ key: 'posture', label: 'eBPF / Posture / CVEs', width: '210px' },
		{ key: 'factors', label: 'Trust Deductions' },
		{ key: 'action', label: 'Recommended Posture', width: '150px' }
	];
</script>

<div class="stack">
	<PageHeader
		title="Early Warning System (EWS)"
		subtitle="GDPR-safe cross-organization burst correlation, STIX 2.1 exchange, and pre-emptive eBPF fleet immunization"
	>
		{#snippet actions()}
			<button class="btn" onclick={exportCycloneDx}>CycloneDX 1.5 SBOM</button>
			{#if auth.can(PERM.MANAGE_DETECTION)}
				<button class="btn" onclick={() => (showStixImport = !showStixImport)}>
					{showStixImport ? 'Close STIX Import' : 'Import STIX 2.1'}
				</button>
			{/if}
			<button class="btn" onclick={loadEws} disabled={loading}>
				{loading ? 'Syncing...' : 'Refresh'}
			</button>
		{/snippet}
	</PageHeader>

	<div class="kpi-grid">
		<div class="kpi-card">
			<div class="kpi-label">Active Advisories</div>
			<div class="kpi-value">{advisories.length}</div>
			<div class="kpi-sub">Cross-org &amp; zkVM-verified</div>
		</div>
		<div class="kpi-card">
			<div class="kpi-label">Pre-Emptive eBPF Hashes</div>
			<div class="kpi-value">{activeHashCount}</div>
			<div class="kpi-sub">{totalImmunized} peer host(s) immunized</div>
		</div>
		<div class="kpi-card">
			<div class="kpi-label">Avg Detection → Advisory</div>
			<div class="kpi-value">{avgLatencyMs} ms</div>
			<div class="kpi-sub">Target KPI: &lt; 15,000 ms</div>
		</div>
		<div class="kpi-card">
			<div class="kpi-label">EWS Response Tier</div>
			<select
				class="tier-select"
				value={responseTier}
				disabled={!auth.can(PERM.MANAGE_DETECTION)}
				onchange={(e) => updatePolicy((e.target as HTMLSelectElement).value)}
			>
				<option value="auto_block_verified">Auto-Block Verified (eBPF)</option>
				<option value="quarantine_on_confirm">Quarantine on Confirm</option>
				<option value="monitor_only">Monitor Only</option>
			</select>
			<div class="kpi-sub">Dual-use civilian/defence policy</div>
		</div>
	</div>

	<DataTable {columns} rows={advisories} emptyText="No cross-organization EWS advisories yet. Waiting for multi-org burst or zkVM-verified attestation.">
		{#snippet row(adv)}
			<td>
				<div class="mono"><strong>{adv.id}</strong></div>
				<div class="muted mono small">{adv.binary_sha256.slice(0, 14)}...</div>
			</td>
			<td>
				<div><strong>{adv.title}</strong></div>
				<div class="muted small">{adv.summary}</div>
				<div class="muted mono small">MITRE {adv.mitre} · {adv.trigger_rule_ids.join(', ')}</div>
			</td>
			<td>
				<div><strong>{adv.affected_org_count}</strong> org(s) · <strong>{adv.affected_host_count}</strong> host(s)</div>
				<div class="muted small">{adv.immunized_hosts.length} immunized</div>
			</td>
			<td>
				<div class="pill tlp">{`TLP:${adv.tlp.toUpperCase()}`}</div>
				{#if adv.zk_verified}
					<div class="pill zk">zkVM Verified</div>
				{/if}
			</td>
			<td>
				<div><strong>{adv.confidence}%</strong> conf.</div>
				<div class="muted mono small">{adv.detection_to_advisory_ms} ms</div>
			</td>
			<td>
				<StatusBadge value={adv.status} />
			</td>
			<td>
				<div class="row-actions">
					{#if auth.can(PERM.LIVE_RESPONSE) && !auth.anonymized}
						<button class="btn primary" onclick={() => broadcastAdvisory(adv)}>
							Immunize Fleet
						</button>
					{/if}
					<button class="btn" onclick={() => runTwinDryRun(adv.binary_sha256)} disabled={twinRunning}>
						Twin Dry-Run
					</button>
					<button class="btn" onclick={() => inspectStix(adv)}>STIX 2.1</button>
					<button class="btn" onclick={() => inspectNis2(adv)}>NIS2 24h</button>
				</div>
			</td>
		{/snippet}
	</DataTable>

	{#if showStixImport}
		<div class="stix-panel">
			<div class="stix-header">
				<strong>Import STIX 2.1 Threat Intelligence Bundle</strong>
				<button class="btn primary" onclick={submitStixImport} disabled={importingStix || !stixImportText.trim()}>
					{importingStix ? 'Importing...' : 'Import Indicators'}
				</button>
			</div>
			<textarea
				class="stix-textarea mono"
				rows="6"
				placeholder="Paste STIX 2.1 bundle JSON with SHA-256 file indicators..."
				bind:value={stixImportText}
			></textarea>
		</div>
	{/if}

	{#if selectedExport}
		<div class="stix-panel">
			<div class="stix-header">
				<div>
					<strong>{selectedExport.title}</strong>
					<span class="muted small"> (GDPR-safe: zero hostnames or internal IPs)</span>
				</div>
				<div class="row-actions">
					<button class="btn primary" onclick={downloadExport}>Download JSON</button>
					<button class="btn" onclick={() => (selectedExport = null)}>Close</button>
				</div>
			</div>
			<pre class="stix-code">{selectedExport.json}</pre>
		</div>
	{/if}

	<div class="section-heading">
		<h3>Pre-Incident Warnings (Predictive Behavioral Scoring)</h3>
		<span class="muted small">{warnings.length} active warning(s) from lineage, capability &amp; CVE/port exposure correlation</span>
	</div>

	<DataTable
		columns={warningColumns}
		rows={warnings}
		emptyText="No pre-incident warnings yet. Baseline ThreatScorer monitors ppid→pid rarity, capability spikes, and CVE exposure."
	>
		{#snippet row(w)}
			<td>
				<div><strong>{w.score}/100</strong></div>
				<StatusBadge value={w.severity} />
			</td>
			<td>
				<div class="mono"><strong>{w.hostname}</strong></div>
				<div class="muted mono small">{w.binary_path} (pid {w.pid})</div>
			</td>
			<td>
				<div class="factor-list">
					{#each w.factors as f (f.code)}
						<div class="factor-chip">
							<span class="mono"><strong>{f.code}</strong> (+{f.weight})</span>
							<span>{f.summary}</span>
						</div>
					{/each}
				</div>
			</td>
			<td>
				<div class="mono small">{w.model}</div>
			</td>
		{/snippet}
	</DataTable>

	<div class="section-heading">
		<h3>Zero Trust Endpoint Scoring (ZTA) &amp; Digital Twin Dry-Run</h3>
		<span class="muted small">Continuous 0–100 trust scoring wired to dynamic eBPF isolation + non-destructive containment replay</span>
	</div>

	<div class="twin-bar">
		<label class="inline-field">
			<span class="small muted">ZTA Threshold</span>
			<input type="number" min="10" max="95" bind:value={ztaThreshold} class="num-input" />
		</label>
		<label class="inline-field">
			<input type="checkbox" bind:checked={ztaAutoEnforce} />
			<span class="small">Auto-Isolate Below Threshold</span>
		</label>
		{#if auth.can(PERM.MANAGE_DETECTION)}
			<button class="btn" onclick={saveZtaPolicy}>Save ZTA Policy</button>
		{/if}
		<input
			type="text"
			class="hash-input mono"
			placeholder="Optional candidate SHA-256 hash for Twin Dry-Run..."
			bind:value={twinCandidateHash}
		/>
		<button class="btn primary" onclick={() => runTwinDryRun()} disabled={twinRunning}>
			{twinRunning ? 'Replaying...' : 'Run Twin Dry-Run'}
		</button>
	</div>

	{#if twinResult}
		<div class="stix-panel">
			<div class="stix-header">
				<div>
					<strong>Digital Twin Dry-Run Result</strong>
					<span class="muted small">
						({twinResult.events_replayed} events · {twinResult.hosts_evaluated} hosts · {twinResult.replay_duration_ms} ms)
					</span>
				</div>
				<button class="btn" onclick={() => (twinResult = null)}>Close</button>
			</div>
			<div class="kpi-grid">
				<div class="kpi-card">
					<div class="kpi-label">Predicted eBPF Blocks</div>
					<div class="kpi-value">{twinResult.predicted_blocks}</div>
				</div>
				<div class="kpi-card">
					<div class="kpi-label">Predicted ZTA Isolations</div>
					<div class="kpi-value">{twinResult.predicted_isolations}</div>
				</div>
				<div class="kpi-card">
					<div class="kpi-label">Estimated False Positives</div>
					<div class="kpi-value">{twinResult.estimated_false_positives}</div>
				</div>
			</div>
		</div>
	{/if}

	<DataTable
		columns={trustColumns}
		rows={trustHosts}
		emptyText="No enrolled endpoints reporting inventory yet."
	>
		{#snippet row(h)}
			<td class="mono"><strong>{h.hostname}</strong></td>
			<td>
				<div><strong>{h.score}/100</strong></div>
				<div class="muted small">Threshold: {h.threshold}</div>
			</td>
			<td class="small">
				<div>eBPF: <strong>{h.ebpf_active ? 'Active' : 'Inactive'}</strong> · Posture: {h.posture_pass_pct}%</div>
				<div class="muted">CVEs: {h.critical_cves} · Alerts: {h.open_alerts} · Warnings: {h.open_warnings}</div>
			</td>
			<td class="small">
				{h.factors.length > 0 ? h.factors.join(' · ') : 'No trust deductions'}
			</td>
			<td>
				<StatusBadge value={h.action} />
			</td>
		{/snippet}
	</DataTable>
</div>

<style>
	.stack { display: flex; flex-direction: column; gap: 16px; }
	.kpi-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(210px, 1fr)); gap: 12px; }
	.kpi-card {
		background: var(--bg-surface, #14171f);
		border: 1px solid var(--border, #262b38);
		border-radius: 8px;
		padding: 14px 16px;
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	.kpi-label { font-size: 0.78rem; text-transform: uppercase; letter-spacing: 0.04em; color: var(--text-muted, #8b94a7); }
	.kpi-value { font-size: 1.5rem; font-weight: 700; }
	.kpi-sub { font-size: 0.78rem; color: var(--text-muted, #8b94a7); }
	.tier-select {
		background: var(--bg-base, #0d1017);
		color: var(--text-primary, #e6eaf2);
		border: 1px solid var(--border, #262b38);
		border-radius: 6px;
		padding: 6px 8px;
		font-size: 0.85rem;
	}
	.muted { color: var(--text-muted, #8b94a7); }
	.small { font-size: 0.78rem; }
	.section-heading { display: flex; flex-direction: column; gap: 2px; margin-top: 8px; }
	.section-heading h3 { margin: 0; font-size: 1rem; font-weight: 600; }
	.factor-list { display: flex; flex-direction: column; gap: 4px; }
	.factor-chip { display: flex; gap: 8px; flex-wrap: wrap; font-size: 0.8rem; }
	.twin-bar {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 10px;
		background: var(--bg-surface, #14171f);
		border: 1px solid var(--border, #262b38);
		border-radius: 8px;
		padding: 10px 12px;
	}
	.inline-field { display: flex; align-items: center; gap: 6px; }
	.num-input, .hash-input {
		background: var(--bg-base, #0d1017);
		color: var(--text-primary, #e6eaf2);
		border: 1px solid var(--border, #262b38);
		border-radius: 6px;
		padding: 5px 8px;
		font-size: 0.82rem;
	}
	.num-input { width: 64px; }
	.hash-input { flex: 1; min-width: 220px; }
	.stix-textarea {
		width: 100%;
		background: var(--bg-base, #0d1017);
		color: var(--text-primary, #e6eaf2);
		border: 1px solid var(--border, #262b38);
		border-radius: 6px;
		padding: 8px;
		font-size: 0.78rem;
		resize: vertical;
	}
	.pill {
		display: inline-block;
		font-size: 0.72rem;
		font-weight: 600;
		padding: 2px 7px;
		border-radius: 4px;
		margin-bottom: 4px;
	}
	.pill.tlp { background: rgba(245, 158, 11, 0.16); color: #f59e0b; border: 1px solid rgba(245, 158, 11, 0.35); }
	.pill.zk { background: rgba(16, 185, 129, 0.15); color: #10b981; border: 1px solid rgba(16, 185, 129, 0.35); margin-left: 4px; }
	.row-actions { display: flex; gap: 6px; flex-wrap: wrap; }
	.stix-panel {
		background: var(--bg-surface, #14171f);
		border: 1px solid var(--border, #262b38);
		border-radius: 8px;
		padding: 14px 16px;
	}
	.stix-header { display: flex; justify-content: space-between; align-items: center; margin-bottom: 10px; gap: 12px; }
	.stix-code {
		background: var(--bg-base, #0d1017);
		border: 1px solid var(--border, #262b38);
		border-radius: 6px;
		padding: 12px;
		overflow-x: auto;
		font-size: 0.78rem;
		max-height: 360px;
	}
</style>
