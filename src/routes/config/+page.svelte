<script lang="ts">
	import { onMount } from 'svelte';
	import {
		SUI_NETWORK,
		THORIUM_PACKAGE_ID,
		GLOBAL_REGISTRY_ID,
		VERIFIER_CONFIG_ID,
		SHARED_PROVER_POOL_ID,
		fetchSharedProverPool,
		fetchOwnedOrgs,
		buildCreateOrgTx,
		buildCreateInviteTx,
		buildCreateInvitesBulkTx,
		buildEnrollWithInviteTx,
		buildEnrollBatchWithInvitesTx,
		buildRevokeInviteTx,
		buildRevokeDeviceTx,
		type OwnedOrganization
	} from '$lib/sui';
	import { wallet } from '$lib/wallet.svelte';
	import { soc } from '$lib/soc.svelte';
	import { apiGet, apiPost } from '$lib/api';
	import { toast } from '$lib/toast.svelte';
	import PageHeader from '$lib/components/PageHeader.svelte';
	import KpiRow, { type KpiItem } from '$lib/components/KpiRow.svelte';
	import FilterBar from '$lib/components/FilterBar.svelte';
	import StatusBadge from '$lib/components/StatusBadge.svelte';

	interface OrgInviteToken {
		token: string;
		invite_hash_hex: string;
		org_id: string;
		org_name: string;
		owner_address: string;
		package_id: string;
		created_unix: number;
		expires_unix: number;
		redeemed_by_host: string | null;
		redeemed_sui_address: string | null;
		bonded_on_chain: boolean;
	}

	const BATCH_PRESETS = [1, 5, 10, 25, 50, 100];

	let sharedProvers = $state<string[]>([]);
	let orgs = $state<OwnedOrganization[]>([]);
	let selectedOrgId = $state<string>('');
	let newOrgName = $state('');
	let creatingOrg = $state(false);
	let batchCount = $state(10);
	let expiresEpoch = $state(0);
	let creatingInvite = $state(false);
	let bulkEnrolling = $state(false);
	let revokingDevice = $state<string | null>(null);
	let invites = $state<OrgInviteToken[]>([]);
	let inviteFilter = $state('All');
	let inviteSearch = $state('');
	let manualAddrByToken = $state<Record<string, string>>({});
	let busyToken = $state<string | null>(null);

	let selectedOrg = $derived(orgs.find((o) => o.orgId === selectedOrgId) ?? orgs[0] ?? null);
	let orgInvites = $derived(
		selectedOrg ? invites.filter((i) => i.org_id === selectedOrg!.orgId) : []
	);
	let availableInvites = $derived(
		orgInvites.filter((i) => !i.redeemed_by_host && !i.bonded_on_chain)
	);
	let redeemedPendingBond = $derived(
		orgInvites.filter(
			(i) => Boolean(i.redeemed_sui_address && i.redeemed_sui_address.startsWith('0x')) && !i.bonded_on_chain
		)
	);

	let filteredInvites = $derived(
		orgInvites.filter((inv) => {
			if (inviteFilter === 'Available' && (inv.redeemed_by_host || inv.bonded_on_chain))
				return false;
			if (inviteFilter === 'Redeemed' && (!inv.redeemed_by_host || inv.bonded_on_chain))
				return false;
			if (inviteFilter === 'Bonded' && !inv.bonded_on_chain) return false;
			const q = inviteSearch.trim().toLowerCase();
			if (!q) return true;
			return (
				inv.token.toLowerCase().includes(q) ||
				inv.invite_hash_hex.toLowerCase().includes(q) ||
				(inv.redeemed_by_host?.toLowerCase().includes(q) ?? false) ||
				(inv.redeemed_sui_address?.toLowerCase().includes(q) ?? false)
			);
		})
	);

	let kpis = $derived<KpiItem[]>([
		{
			label: 'Owned Organizations',
			value: orgs.length,
			tone: 'accent',
			hint: selectedOrg ? `Active: ${selectedOrg.name}` : 'Create an org below'
		},
		{
			label: 'Enrolled Endpoints',
			value: selectedOrg ? selectedOrg.devices.length : 0,
			tone: 'success',
			hint: 'Authorized in Organization.devices'
		},
		{
			label: 'Available Single-Use Codes',
			value: availableInvites.length,
			tone: 'default',
			hint: selectedOrg ? `${selectedOrg.inviteCount} commitments on-chain` : 'Unredeemed codes'
		},
		{
			label: 'Awaiting Chain Bond',
			value: redeemedPendingBond.length,
			tone: redeemedPendingBond.length > 0 ? 'warning' : 'default',
			hint: 'Redeemed via --enroll'
		}
	]);

	function bytesToHex(bytes: Uint8Array): string {
		return Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
	}

	function hexToBytes(hex: string): Uint8Array {
		const clean = hex.replace(/^0x/i, '');
		const out = new Uint8Array(clean.length / 2);
		for (let i = 0; i < out.length; i++) {
			out[i] = parseInt(clean.slice(i * 2, i * 2 + 2), 16);
		}
		return out;
	}

	async function sha256Bytes(input: Uint8Array): Promise<Uint8Array> {
		const buf = await crypto.subtle.digest('SHA-256', input as BufferSource);
		return new Uint8Array(buf);
	}

	async function loadOrgsAndInvites() {
		if (wallet.connected && wallet.address) {
			const owned = await fetchOwnedOrgs(wallet.address);
			orgs = owned;
			if (owned.length > 0 && !owned.some((o) => o.orgId === selectedOrgId)) {
				selectedOrgId = owned[0].orgId;
			}
		} else {
			orgs = [];
		}
		if (soc.controlPlaneOnline) {
			const list = await apiGet<OrgInviteToken[]>(soc.controlPlaneUrl, '/api/v1/orgs/invites');
			if (list) invites = list;
		}
	}

	onMount(async () => {
		try {
			const pool = await fetchSharedProverPool();
			if (pool) sharedProvers = pool.provers;
		} catch {
			// Devnet offline
		}
		await loadOrgsAndInvites();
	});

	$effect(() => {
		if (wallet.connected && wallet.address) {
			void loadOrgsAndInvites();
		}
	});

	async function createOrganization() {
		const name = newOrgName.trim();
		if (!name) {
			toast.push('Enter an organization name', 'error');
			return;
		}
		creatingOrg = true;
		try {
			const tx = buildCreateOrgTx(name);
			await wallet.signAndExecuteTransaction(tx);
			newOrgName = '';
			toast.push(`Created Organization "${name}" on Sui ${SUI_NETWORK}`, 'success');
			await loadOrgsAndInvites();
		} catch (err) {
			toast.push(err instanceof Error ? err.message : String(err), 'error');
		} finally {
			creatingOrg = false;
		}
	}

	async function createInviteBatchOnChain() {
		if (!selectedOrg) {
			toast.push('Create or select an organization first', 'error');
			return;
		}
		const count = Math.max(1, Math.min(500, Math.floor(Number(batchCount) || 1)));
		const epochLimit = Math.max(0, Math.floor(Number(expiresEpoch) || 0));
		creatingInvite = true;
		try {
			const seenTokens = new Set<string>();
			const items: Array<{ token: string; invite_hash_hex: string; commitment: Uint8Array }> = [];
			while (items.length < count) {
				const rand = crypto.getRandomValues(new Uint8Array(16));
				const token = `thor_inv_${bytesToHex(rand)}`;
				if (seenTokens.has(token)) continue;
				seenTokens.add(token);
				const preimage = new TextEncoder().encode(token);
				const commitment = await sha256Bytes(preimage);
				items.push({
					token,
					invite_hash_hex: bytesToHex(commitment),
					commitment
				});
			}

			const tx =
				items.length === 1
					? buildCreateInviteTx(selectedOrg.orgId, items[0].commitment, epochLimit)
					: buildCreateInvitesBulkTx(
							selectedOrg.orgId,
							items.map((x) => x.commitment),
							epochLimit
						);
			await wallet.signAndExecuteTransaction(tx);

			if (soc.controlPlaneOnline) {
				const created = await apiPost<OrgInviteToken[]>(
					soc.controlPlaneUrl,
					'/api/v1/orgs/invites/bulk',
					{
						items: items.map(({ token, invite_hash_hex }) => ({ token, invite_hash_hex })),
						org_id: selectedOrg.orgId,
						org_name: selectedOrg.name,
						owner_address: wallet.address,
						package_id: THORIUM_PACKAGE_ID,
						ttl_hours: 24
					}
				);
				if (created) {
					invites = [...created, ...invites];
				}
			} else {
				const now = Math.floor(Date.now() / 1000);
				const localBatch: OrgInviteToken[] = items.map(({ token, invite_hash_hex }) => ({
					token,
					invite_hash_hex,
					org_id: selectedOrg!.orgId,
					org_name: selectedOrg!.name,
					owner_address: wallet.address,
					package_id: THORIUM_PACKAGE_ID,
					created_unix: now,
					expires_unix: now + 86400,
					redeemed_by_host: null,
					redeemed_sui_address: null,
					bonded_on_chain: false
				}));
				invites = [...localBatch, ...invites];
			}
			toast.push(`Committed ${items.length} unique single-use invite(s) on Sui`, 'success');
			await loadOrgsAndInvites();
		} catch (err) {
			toast.push(err instanceof Error ? err.message : String(err), 'error');
		} finally {
			creatingInvite = false;
		}
	}

	async function completeEnrollWithInvite(inv: OrgInviteToken) {
		if (!selectedOrg) return;
		const addr = (inv.redeemed_sui_address ?? manualAddrByToken[inv.token] ?? '').trim();
		if (!addr.startsWith('0x') || addr.length < 42) {
			toast.push('Endpoint must redeem invite first (or enter its 0x... Sui address)', 'error');
			return;
		}
		busyToken = inv.token;
		try {
			const preimage = new TextEncoder().encode(inv.token);
			const tx = buildEnrollWithInviteTx(selectedOrg.orgId, preimage, addr);
			await wallet.signAndExecuteTransaction(tx);
			if (soc.controlPlaneOnline) {
				await apiPost(soc.controlPlaneUrl, '/api/v1/orgs/invites/bonded', {
					token: inv.token
				});
			}
			invites = invites.map((i) => (i.token === inv.token ? { ...i, bonded_on_chain: true } : i));
			toast.push(`Enrolled endpoint ${addr.slice(0, 10)}... into ${selectedOrg.name}`, 'success');
			await loadOrgsAndInvites();
		} catch (err) {
			toast.push(err instanceof Error ? err.message : String(err), 'error');
		} finally {
			busyToken = null;
		}
	}

	async function enrollAllRedeemedOnChain() {
		if (!selectedOrg || redeemedPendingBond.length === 0) return;
		bulkEnrolling = true;
		try {
			const batchItems = redeemedPendingBond.map((inv) => ({
				token: inv.token,
				preimageBytes: new TextEncoder().encode(inv.token),
				deviceAddress: inv.redeemed_sui_address!
			}));
			const tx = buildEnrollBatchWithInvitesTx(
				selectedOrg.orgId,
				batchItems.map(({ preimageBytes, deviceAddress }) => ({ preimageBytes, deviceAddress }))
			);
			await wallet.signAndExecuteTransaction(tx);
			if (soc.controlPlaneOnline) {
				await Promise.all(
					batchItems.map((b) =>
						apiPost(soc.controlPlaneUrl, '/api/v1/orgs/invites/bonded', { token: b.token })
					)
				);
			}
			const bondedSet = new Set(batchItems.map((b) => b.token));
			invites = invites.map((i) => (bondedSet.has(i.token) ? { ...i, bonded_on_chain: true } : i));
			toast.push(`Bonded ${batchItems.length} endpoint(s) on-chain in one PTB`, 'success');
			await loadOrgsAndInvites();
		} catch (err) {
			toast.push(err instanceof Error ? err.message : String(err), 'error');
		} finally {
			bulkEnrolling = false;
		}
	}

	async function revokeInviteOnChain(inv: OrgInviteToken) {
		if (!selectedOrg || !inv.invite_hash_hex) return;
		busyToken = inv.token;
		try {
			const hashBytes = hexToBytes(inv.invite_hash_hex);
			const tx = buildRevokeInviteTx(selectedOrg.orgId, hashBytes);
			await wallet.signAndExecuteTransaction(tx);
			invites = invites.filter((i) => i.token !== inv.token);
			toast.push(`Revoked invite commitment ${inv.invite_hash_hex.slice(0, 12)}...`, 'info');
			await loadOrgsAndInvites();
		} catch (err) {
			toast.push(err instanceof Error ? err.message : String(err), 'error');
		} finally {
			busyToken = null;
		}
	}

	async function revokeEnrolledDevice(deviceAddress: string) {
		if (!selectedOrg) return;
		revokingDevice = deviceAddress;
		try {
			const tx = buildRevokeDeviceTx(selectedOrg.orgId, deviceAddress);
			await wallet.signAndExecuteTransaction(tx);
			toast.push(`Revoked device ${deviceAddress.slice(0, 10)}... from ${selectedOrg.name}`, 'info');
			await loadOrgsAndInvites();
		} catch (err) {
			toast.push(err instanceof Error ? err.message : String(err), 'error');
		} finally {
			revokingDevice = null;
		}
	}

	function copyAvailableCodes() {
		if (availableInvites.length === 0) {
			toast.push('No unredeemed invite codes available', 'info');
			return;
		}
		const text = availableInvites.map((i) => i.token).join('\n');
		void navigator.clipboard?.writeText(text);
		toast.push(`Copied ${availableInvites.length} single-use invite code(s)`, 'success');
	}

	function exportUnredeemedCsv() {
		if (availableInvites.length === 0) {
			toast.push('No unredeemed invite codes to export', 'info');
			return;
		}
		const header = 'token,invite_sha256_hex,org_id,enroll_command';
		const rows = availableInvites.map(
			(i) =>
				`"${i.token}","${i.invite_hash_hex}","${i.org_id}","thorium-agent --enroll ${i.token} --org-id ${i.org_id} --control-plane-url ${soc.controlPlaneUrl}"`
		);
		const blob = new Blob([[header, ...rows].join('\n')], { type: 'text/csv;charset=utf-8' });
		const url = URL.createObjectURL(blob);
		const a = document.createElement('a');
		a.href = url;
		a.download = `thorium-invites-${selectedOrg?.name.toLowerCase().replace(/\s+/g, '-') ?? 'org'}.csv`;
		a.click();
		URL.revokeObjectURL(url);
	}

	function exportProvisionScript() {
		if (availableInvites.length === 0 || !selectedOrg) {
			toast.push('Generate unredeemed invite codes first', 'info');
			return;
		}
		const lines = [
			'#!/usr/bin/env bash',
			'set -euo pipefail',
			`# Single-use enrollment pool for Organization: ${selectedOrg.name} (${selectedOrg.orgId})`,
			'# Pass INVITE_TOKEN=<one-of-the-codes-below> on each target VM:',
			'# Codes:',
			...availableInvites.map((i) => `#   ${i.token}`),
			'',
			'INVITE_TOKEN="${1:?Usage: ./enroll_endpoint.sh <thor_inv_token>}"',
			`sudo /opt/thorium/bin/thorium-agent --config /etc/thorium/agent.toml --enroll "$INVITE_TOKEN" --org-id "${selectedOrg.orgId}" --control-plane-url "${soc.controlPlaneUrl}" --once`
		];
		const blob = new Blob([lines.join('\n') + '\n'], { type: 'text/x-shellscript;charset=utf-8' });
		const url = URL.createObjectURL(blob);
		const a = document.createElement('a');
		a.href = url;
		a.download = 'enroll_endpoint.sh';
		a.click();
		URL.revokeObjectURL(url);
	}

	function copyEnrollmentCmd(inv: OrgInviteToken) {
		const cmd = `thorium-agent --enroll ${inv.token} --org-id ${inv.org_id} --control-plane-url ${soc.controlPlaneUrl}`;
		void navigator.clipboard?.writeText(cmd);
		toast.push('Copied endpoint enrollment command', 'success');
	}

	function hostForAddress(addr: string): string | null {
		const fromInv = invites.find((i) => i.redeemed_sui_address === addr)?.redeemed_by_host;
		if (fromInv) return fromInv;
		const fromEp = soc.endpoints.find((e) => e.suiAddress === addr)?.hostname;
		return fromEp ?? null;
	}

	let agentToml = $derived(`key_path = "/etc/thorium/agent.key"
sui_rpc_url = "https://fullnode.${SUI_NETWORK}.sui.io:443"
global_registry_id = "${GLOBAL_REGISTRY_ID}"
${selectedOrg ? `org_id = "${selectedOrg.orgId}"\n` : ''}${availableInvites[0] ? `invite_token = "${availableInvites[0].token}"\n` : ''}prover_endpoint = "unix:///run/thorium/prover.sock"
ebpf_elf_path = "/opt/thorium/bin/thorium-ebpf"
ws_listen_addr = "0.0.0.0:9443"
tls_cert_path = "/etc/thorium/ws-cert.pem"
tls_key_path = "/etc/thorium/ws-key.pem"
network_isolation = false
allowed_egress_ips = ["127.0.0.1"]
control_plane_url = "${soc.controlPlaneUrl}"`);

	function copyConfig() {
		void navigator.clipboard?.writeText(agentToml);
		toast.push('Copied agent.toml to clipboard', 'success');
	}
</script>

<div class="stack">
	<PageHeader
		title="Organization &amp; Bulk Invite Enrollment"
		subtitle="Create an on-chain Organization, generate batches of unique single-use SHA-256 invite codes, and bond enrolled endpoints"
	>
		{#snippet actions()}
			<button class="btn" onclick={() => void loadOrgsAndInvites()}>Refresh State</button>
			<button class="btn" onclick={copyConfig}>Copy agent.toml</button>
		{/snippet}
	</PageHeader>

	<KpiRow items={kpis} />

	<section class="panel card">
		<div class="card-head">
			<h2>1. On-Chain Organization ({orgs.length})</h2>
			<span class="mono muted">Owner: {wallet.shortAddress || 'Not connected'}</span>
		</div>

		<div class="form-row">
			<input
				type="text"
				bind:value={newOrgName}
				placeholder="New Organization Name (e.g. Acme SecOps)"
				onkeydown={(e) => e.key === 'Enter' && void createOrganization()}
			/>
			<button class="btn btn-primary" disabled={creatingOrg} onclick={() => void createOrganization()}>
				{creatingOrg ? 'Signing Tx...' : 'Create Organization On-Chain'}
			</button>
		</div>

		{#if orgs.length > 0}
			<div class="org-list">
				{#each orgs as org}
					<button
						type="button"
						class="org-item"
						class:active={selectedOrg?.orgId === org.orgId}
						onclick={() => (selectedOrgId = org.orgId)}
					>
						<div>
							<strong>{org.name}</strong>
							<div class="mono sub">{org.orgId}</div>
						</div>
						<div class="org-badges mono">
							<span>{org.devices.length} enrolled</span>
							<span>{org.inviteCount} open invites</span>
							<span>{org.provers.length} provers</span>
						</div>
					</button>
				{/each}
			</div>
		{:else}
			<p class="muted">
				No Organizations owned by {wallet.shortAddress || 'your wallet'} on package
				<code class="mono">{THORIUM_PACKAGE_ID.slice(0, 12)}...</code> yet. Enter a name above to deploy
				your first `Organization` + `OrgAdminCap`.
			</p>
		{/if}
	</section>

	{#if selectedOrg}
		<section class="panel card">
			<div class="card-head">
				<div>
					<h2>2. Bulk Unique Single-Use Invite Codes — {selectedOrg.name}</h2>
					<p class="muted">
						Commits up to 500 unique `SHA-256(token)` hashes in one Sui transaction
						(`create_invites_bulk`). Plaintext codes remain off-chain and are consumed on first use.
					</p>
				</div>
			</div>

			<div class="bulk-generator">
				<div class="preset-group">
					<span class="field-label">Batch Size</span>
					<div class="presets">
						{#each BATCH_PRESETS as preset}
							<button
								type="button"
								class="preset-btn mono"
								class:active={batchCount === preset}
								onclick={() => (batchCount = preset)}
							>
								{preset}
							</button>
						{/each}
						<input
							type="number"
							min="1"
							max="500"
							class="mono batch-input"
							bind:value={batchCount}
							title="Custom batch size (1–500)"
						/>
					</div>
				</div>

				<div class="preset-group">
					<span class="field-label">Max Sui Epoch (0 = none)</span>
					<input
						type="number"
						min="0"
						class="mono batch-input"
						bind:value={expiresEpoch}
						placeholder="0"
					/>
				</div>

				<div class="gen-actions">
					<button
						class="btn btn-primary"
						disabled={creatingInvite}
						onclick={() => void createInviteBatchOnChain()}
					>
						{creatingInvite
							? 'Committing Batch...'
							: `Generate ${Math.max(1, Number(batchCount) || 1)} Unique Code(s)`}
					</button>
					{#if redeemedPendingBond.length > 0}
						<button
							class="btn btn-primary"
							disabled={bulkEnrolling}
							onclick={() => void enrollAllRedeemedOnChain()}
						>
							{bulkEnrolling
								? 'Bonding PTB...'
								: `Bond All Redeemed (${redeemedPendingBond.length}) On-Chain`}
						</button>
					{/if}
					{#if availableInvites.length > 0}
						<button class="btn" onclick={copyAvailableCodes}>
							Copy Codes ({availableInvites.length})
						</button>
						<button class="btn" onclick={exportUnredeemedCsv}>Export CSV</button>
						<button class="btn" onclick={exportProvisionScript}>Export .sh</button>
					{/if}
				</div>
			</div>

			<FilterBar
				options={['All', 'Available', 'Redeemed', 'Bonded']}
				bind:selected={inviteFilter}
				bind:search={inviteSearch}
				searchPlaceholder="Filter by code, SHA-256 hash, hostname, or 0x address..."
				countLabel="{filteredInvites.length} of {orgInvites.length} codes"
			/>

			{#if filteredInvites.length > 0}
				<div class="invite-list">
					{#each filteredInvites as inv}
						<div class="invite-row">
							<div class="invite-info">
								<div class="mono"><strong>{inv.token}</strong></div>
								<div class="mono sub">
									Commitment SHA-256: {inv.invite_hash_hex
										? `${inv.invite_hash_hex.slice(0, 28)}...`
										: '—'}
								</div>
								<div class="mono sub">
									{#if inv.redeemed_by_host}
										Redeemed by <strong>{inv.redeemed_by_host}</strong> ({inv.redeemed_sui_address})
									{:else}
										Single-use · Unredeemed
									{/if}
								</div>
							</div>

							<div class="invite-actions">
								<StatusBadge
									value={inv.bonded_on_chain
										? 'Passing'
										: inv.redeemed_by_host
											? 'Investigating'
											: 'Pending'}
								/>
								{#if !inv.bonded_on_chain}
									<button class="btn" onclick={() => copyEnrollmentCmd(inv)}>Copy Enroll Cmd</button>
									{#if !inv.redeemed_sui_address}
										<input
											type="text"
											class="mono addr-input"
											bind:value={manualAddrByToken[inv.token]}
											placeholder="0x... endpoint Sui addr"
										/>
									{/if}
									<button
										class="btn btn-primary"
										disabled={busyToken === inv.token}
										onclick={() => void completeEnrollWithInvite(inv)}
									>
										{busyToken === inv.token ? 'Signing...' : 'Enroll On-Chain'}
									</button>
									{#if inv.invite_hash_hex}
										<button
											class="btn btn-danger"
											disabled={busyToken === inv.token}
											onclick={() => void revokeInviteOnChain(inv)}
										>
											Revoke
										</button>
									{/if}
								{/if}
							</div>
						</div>
					{/each}
				</div>
			{:else}
				<p class="muted">No invite codes match the selected filter.</p>
			{/if}
		</section>

		<section class="panel card">
			<h2>3. On-Chain Enrolled Endpoints — {selectedOrg.name} ({selectedOrg.devices.length})</h2>
			{#if selectedOrg.devices.length === 0}
				<p class="muted">
					No endpoints bonded in `Organization.devices` yet. Generate an invite batch above, run
					`thorium-agent --enroll &lt;code&gt;` on an endpoint, and click <strong>Enroll On-Chain</strong>.
				</p>
			{:else}
				<div class="invite-list">
					{#each selectedOrg.devices as devAddr}
						{@const host = hostForAddress(devAddr)}
						<div class="invite-row">
							<div>
								{#if host}
									<strong>{host}</strong>
									<div class="mono sub">{devAddr}</div>
								{:else}
									<code class="mono">{devAddr}</code>
								{/if}
							</div>
							<div class="invite-actions">
								<StatusBadge value="Passing" />
								<button
									class="btn btn-danger"
									disabled={revokingDevice === devAddr}
									onclick={() => void revokeEnrolledDevice(devAddr)}
								>
									{revokingDevice === devAddr ? 'Revoking...' : 'Revoke Device'}
								</button>
							</div>
						</div>
					{/each}
				</div>
			{/if}
		</section>
	{/if}

	<section class="panel card">
		<h2>Deployed Sui {SUI_NETWORK.toUpperCase()} Contracts</h2>
		<div class="kv"><span>Package ID</span><code class="mono">{THORIUM_PACKAGE_ID}</code></div>
		<div class="kv"><span>GlobalRegistry</span><code class="mono">{GLOBAL_REGISTRY_ID}</code></div>
		<div class="kv"><span>VerifierConfig (BN254 Groth16)</span><code class="mono">{VERIFIER_CONFIG_ID}</code></div>
		<div class="kv"><span>SharedProverPool</span><code class="mono">{SHARED_PROVER_POOL_ID}</code></div>
	</section>

	<section class="panel card">
		<h2>Shared Prover Pool ({sharedProvers.length})</h2>
		{#if sharedProvers.length === 0}
			<p class="muted">No community prover nodes registered in SharedProverPool yet.</p>
		{:else}
			<ul class="prover-list">
				{#each sharedProvers as p}
					<li><code class="mono">{p}</code></li>
				{/each}
			</ul>
		{/if}
	</section>

	<section class="panel card">
		<h2>Agent Configuration Template (agent.toml)</h2>
		<pre class="toml-box mono">{agentToml}</pre>
	</section>
</div>

<style>
	.stack { display: flex; flex-direction: column; gap: 16px; }
	.card { padding: 18px; display: flex; flex-direction: column; gap: 12px; }
	.card h2 { font-size: 0.95rem; }
	.card-head { display: flex; justify-content: space-between; align-items: flex-start; gap: 12px; }
	.form-row, .invite-actions, .gen-actions, .presets {
		display: flex;
		gap: 8px;
		flex-wrap: wrap;
		align-items: center;
	}
	.bulk-generator {
		display: flex;
		justify-content: space-between;
		align-items: flex-end;
		flex-wrap: wrap;
		gap: 14px;
		padding: 12px;
		border-radius: 6px;
		background: var(--bg-primary);
		border: 1px solid var(--border-color);
	}
	.preset-group {
		display: flex;
		flex-direction: column;
		gap: 5px;
	}
	.field-label {
		font-size: 0.68rem;
		text-transform: uppercase;
		font-weight: 600;
		color: var(--text-secondary);
	}
	.preset-btn {
		padding: 5px 10px;
		border-radius: 5px;
		background: var(--bg-secondary);
		border: 1px solid var(--border-color);
		color: var(--text-secondary);
		font-size: 0.78rem;
		cursor: pointer;
	}
	.preset-btn.active {
		border-color: var(--accent-primary);
		color: var(--text-primary);
		background: var(--bg-tertiary);
	}
	.form-row input {
		flex: 1;
		min-width: 220px;
		background: var(--bg-primary);
		border: 1px solid var(--border-color);
		color: var(--text-primary);
		padding: 7px 10px;
		border-radius: 6px;
		font-size: 0.82rem;
	}
	.addr-input {
		width: 190px;
		background: var(--bg-secondary);
		border: 1px solid var(--border-color);
		color: var(--text-primary);
		padding: 5px 8px;
		border-radius: 6px;
		font-size: 0.76rem;
	}
	.batch-input {
		width: 82px;
		background: var(--bg-secondary);
		border: 1px solid var(--border-color);
		color: var(--text-primary);
		padding: 5px 8px;
		border-radius: 6px;
		font-size: 0.8rem;
	}
	.org-list, .invite-list {
		display: flex;
		flex-direction: column;
		gap: 6px;
		max-height: 360px;
		overflow-y: auto;
	}
	.org-item, .invite-row {
		display: flex;
		justify-content: space-between;
		align-items: center;
		flex-wrap: wrap;
		gap: 12px;
		padding: 10px 12px;
		border-radius: 6px;
		background: var(--bg-primary);
		border: 1px solid var(--border-color);
		color: var(--text-primary);
		text-align: left;
	}
	.org-item { cursor: pointer; }
	.org-item.active { border-color: var(--accent-primary); background: var(--bg-tertiary); }
	.org-badges { display: flex; gap: 10px; font-size: 0.75rem; color: var(--text-secondary); }
	.sub { font-size: 0.72rem; color: var(--text-secondary); word-break: break-all; }
	.kv { display: flex; justify-content: space-between; align-items: center; gap: 16px; border-bottom: 1px solid var(--border-color); padding-bottom: 8px; font-size: 0.82rem; }
	.kv:last-child { border-bottom: none; padding-bottom: 0; }
	.kv span { color: var(--text-secondary); }
	.kv code { color: var(--accent-secondary); word-break: break-all; }
	.muted { color: var(--text-secondary); font-size: 0.82rem; }
	.prover-list { list-style: none; display: flex; flex-direction: column; gap: 6px; font-size: 0.82rem; }
	.toml-box { background: var(--bg-primary); border: 1px solid var(--border-color); border-radius: 6px; padding: 12px; font-size: 0.78rem; overflow-x: auto; }
</style>
