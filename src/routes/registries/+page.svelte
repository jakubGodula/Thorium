<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import {
		fetchGlobalRegistry,
		buildPublishBlockingRuleTx,
		SUI_NETWORK,
		THORIUM_PACKAGE_ID,
		GLOBAL_REGISTRY_ID,
		VERIFIER_CONFIG_ID,
		SHARED_PROVER_POOL_ID,
		XDR_CONFIG_ID,
		type GlobalRegistryState
	} from '$lib/sui';
	import { soc } from '$lib/soc.svelte';
	import { decodePublicAttestation } from '$lib/attestation';
	import { toast } from '$lib/toast.svelte';
	import PageHeader from '$lib/components/PageHeader.svelte';
	import KpiRow, { type KpiItem } from '$lib/components/KpiRow.svelte';
	import StatusBadge from '$lib/components/StatusBadge.svelte';

	let registry = $state<GlobalRegistryState | null>(null);
	let patternId = $state(1);
	let ruleName = $state('');
	let targetHashHex = $state('');
	let selectedProofId = $state<string | null>(null);
	let customHex = $state('');

	onMount(async () => {
		const proofParam = page.url.searchParams.get('proof');
		if (proofParam) selectedProofId = proofParam;
		try {
			registry = await fetchGlobalRegistry();
		} catch {
			// Devnet offline
		}
	});

	let selectedProof = $derived(
		soc.zkProofs.find((p) => p.id === selectedProofId) ?? soc.zkProofs[0] ?? null
	);

	let activeHex = $derived(customHex.trim() || selectedProof?.publicInputsHex || '');
	let decoded = $derived(decodePublicAttestation(activeHex));

	const explorerObjects = [
		{ label: 'Package', id: THORIUM_PACKAGE_ID },
		{ label: 'GlobalRegistry', id: GLOBAL_REGISTRY_ID },
		{ label: 'VerifierConfig', id: VERIFIER_CONFIG_ID },
		{ label: 'ProverPool', id: SHARED_PROVER_POOL_ID },
		{ label: 'XDRConfig', id: XDR_CONFIG_ID }
	];

	let kpis = $derived<KpiItem[]>([
		{
			label: 'Verified Malicious Binaries',
			value: registry ? registry.verifiedBinaryCount : '—',
			tone: 'accent',
			hint: 'zk-Backed GlobalRegistry'
		},
		{
			label: 'Published Blocking Rules',
			value: registry ? Math.max(0, registry.nextRuleId - 1) : '—',
			tone: 'default',
			hint: `Object ${GLOBAL_REGISTRY_ID.slice(0, 12)}...`
		},
		{
			label: 'zkVM Proof Records',
			value: soc.zkProofs.length,
			tone: 'success',
			hint: '108-byte PublicAttestation'
		}
	]);

	function previewPublishTx() {
		if (!ruleName.trim() || targetHashHex.trim().length < 64) {
			toast.push('Provide a rule name and a 64-char SHA-256 hex hash.', 'error');
			return;
		}
		buildPublishBlockingRuleTx(patternId, ruleName.trim(), targetHashHex.trim());
		toast.push(`Built Sui PTB for publish_blocking_rule("${ruleName.trim()}")`, 'success');
	}
</script>

<div class="stack">
	<PageHeader
		title="Threat Intel &amp; Public Registries"
		subtitle="On-chain Sui GlobalRegistry hash blocklists, explorer deep-links, and 108-byte PublicAttestation decoder"
	/>

	<KpiRow items={kpis} />

	<section class="panel form-card">
		<h2>Sui {SUI_NETWORK} On-Chain Objects (SuiScan)</h2>
		<div class="explorer-links">
			{#each explorerObjects as obj}
				<a
					class="explorer-pill mono"
					href={`https://suiscan.xyz/${SUI_NETWORK}/object/${obj.id}`}
					target="_blank"
					rel="noreferrer"
				>
					<span class="pill-label">{obj.label}</span>
					<span>{obj.id.slice(0, 10)}...{obj.id.slice(-6)} ↗</span>
				</a>
			{/each}
		</div>
	</section>

	<section class="panel form-card">
		<h2>Publish Crowdsourced Blocking Rule</h2>
		<div class="form-row">
			<input type="number" min="1" bind:value={patternId} placeholder="Pattern ID" />
			<input type="text" bind:value={ruleName} placeholder="Rule Name (e.g. Block Dropper)" />
			<input type="text" class="mono" bind:value={targetHashHex} placeholder="64-char SHA-256 Hex" />
			<button class="btn btn-primary" onclick={previewPublishTx}>Build Sui Tx</button>
		</div>
	</section>

	<div class="inspector-grid">
		<section class="panel form-card">
			<h2>zkVM Proof Records ({soc.zkProofs.length})</h2>
			<div class="proof-list">
				{#each soc.zkProofs.slice(0, 20) as proof}
					<button
						type="button"
						class="proof-item"
						class:active={selectedProof?.id === proof.id && !customHex.trim()}
						onclick={() => {
							customHex = '';
							selectedProofId = proof.id;
						}}
					>
						<div class="proof-top">
							<span class="mono">{proof.id}</span>
							<StatusBadge value={proof.status} />
						</div>
						<div class="proof-sub mono">
							{proof.hostname} · pattern #{proof.behaviorPatternId} · {proof.binarySha256Hex.slice(0, 16)}...
						</div>
					</button>
				{/each}
			</div>
		</section>

		<section class="panel form-card">
			<h2>108-Byte PublicAttestation Inspector</h2>
			<input
				type="text"
				class="mono hex-input"
				bind:value={customHex}
				placeholder="Paste 216-char PublicAttestation hex (or select a proof on the left)"
			/>
			{#if decoded.valid}
				<div class="decoded-grid">
					<div class="d-cell">
						<span>Binary SHA-256 (32B)</span>
						<code class="mono">{decoded.binarySha256}</code>
					</div>
					<div class="d-cell">
						<span>Evidence Commitment (32B)</span>
						<code class="mono">{decoded.evidenceCommitment}</code>
					</div>
					<div class="d-cell">
						<span>Nullifier (32B)</span>
						<code class="mono">{decoded.nullifier}</code>
					</div>
					<div class="d-row">
						<div class="d-cell">
							<span>Behavior Pattern (4B)</span>
							<strong class="mono">#{decoded.behaviorPatternId}</strong>
						</div>
						<div class="d-cell">
							<span>Epoch Day (4B)</span>
							<strong class="mono">{decoded.epochDay} ({decoded.epochDateUtc})</strong>
						</div>
						<div class="d-cell">
							<span>Capability Bitmask (4B)</span>
							<strong class="mono">0x{decoded.capabilityBitmask.toString(16).padStart(8, '0')}</strong>
						</div>
					</div>
					{#if decoded.capabilities.length > 0}
						<div class="cap-row">
							{#each decoded.capabilities as cap}
								<span class="cap-badge mono">{cap}</span>
							{/each}
						</div>
					{/if}
				</div>
			{:else}
				<p class="muted">
					Select a proof record or paste a 108-byte (216 hex chars) PublicAttestation payload
					(current length: {decoded.byteLength} bytes).
				</p>
			{/if}
		</section>
	</div>
</div>

<style>
	.stack { display: flex; flex-direction: column; gap: 16px; }
	.muted { color: var(--text-secondary); font-size: 0.82rem; }
	.form-card { padding: 18px; display: flex; flex-direction: column; gap: 12px; }
	.form-card h2 { font-size: 0.95rem; }
	.form-row { display: flex; gap: 10px; flex-wrap: wrap; }
	.form-row input, .hex-input {
		background: var(--bg-primary);
		border: 1px solid var(--border-color);
		color: var(--text-primary);
		padding: 7px 10px;
		border-radius: 6px;
		font-size: 0.82rem;
	}
	.form-row input[type='number'] { width: 110px; }
	.form-row input[type='text'] { flex: 1; min-width: 200px; }
	.explorer-links { display: flex; flex-wrap: wrap; gap: 8px; }
	.explorer-pill {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		padding: 6px 10px;
		border-radius: 6px;
		background: var(--bg-primary);
		border: 1px solid var(--border-color);
		color: var(--text-primary);
		text-decoration: none;
		font-size: 0.76rem;
	}
	.explorer-pill:hover { border-color: var(--accent-primary); }
	.pill-label { color: var(--accent-primary); font-weight: 600; }
	.inspector-grid { display: grid; grid-template-columns: 360px 1fr; gap: 16px; }
	.proof-list { display: flex; flex-direction: column; gap: 6px; max-height: 360px; overflow-y: auto; }
	.proof-item {
		text-align: left;
		background: var(--bg-primary);
		border: 1px solid var(--border-color);
		border-radius: 6px;
		padding: 8px 10px;
		color: var(--text-primary);
		cursor: pointer;
	}
	.proof-item.active { border-color: var(--accent-primary); background: var(--bg-tertiary); }
	.proof-top { display: flex; justify-content: space-between; align-items: center; font-size: 0.78rem; }
	.proof-sub { font-size: 0.7rem; color: var(--text-secondary); margin-top: 4px; }
	.decoded-grid { display: flex; flex-direction: column; gap: 10px; }
	.d-row { display: grid; grid-template-columns: repeat(3, 1fr); gap: 10px; }
	.d-cell {
		background: var(--bg-primary);
		border: 1px solid var(--border-color);
		border-radius: 6px;
		padding: 8px 10px;
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.d-cell span { font-size: 0.68rem; color: var(--text-secondary); text-transform: uppercase; }
	.d-cell code { font-size: 0.74rem; word-break: break-all; }
	.d-cell strong { font-size: 0.84rem; }
	.cap-row { display: flex; flex-wrap: wrap; gap: 6px; }
	.cap-badge {
		font-size: 0.7rem;
		padding: 2px 8px;
		border-radius: 4px;
		background: rgba(59, 130, 246, 0.14);
		border: 1px solid rgba(59, 130, 246, 0.35);
		color: var(--accent-primary);
	}
</style>
