<script lang="ts">
	import { wallet } from '$lib/wallet.svelte';
	import { auth } from '$lib/auth.svelte';
	import { soc } from '$lib/soc.svelte';
	import { apiGet, apiPost } from '$lib/api';
	import { generateInviteBatch } from '$lib/invites';
	import {
		THORIUM_PACKAGE_ID,
		buildCreateOrgTx,
		buildCreateInvitesBulkTx,
		buildEnrollBatchWithInvitesTx
	} from '$lib/sui';
	import { toast } from '$lib/toast.svelte';
	import { onMount } from 'svelte';

	interface Invite {
		token: string;
		invite_hash_hex: string;
		redeemed_by_host: string | null;
		redeemed_sui_address: string | null;
		bonded_on_chain: boolean;
	}

	let tab = $state<'create' | 'join'>('create');
	let orgName = $state('');
	let joinCode = $state('');
	let batch = $state(5);
	let busy = $state(false);
	let invites = $state<Invite[]>([]);

	let hasOrg = $derived(auth.orgs.length > 0);
	let available = $derived(invites.filter((i) => !i.redeemed_by_host));
	let redeemedPending = $derived(
		invites.filter((i) => i.redeemed_sui_address && !i.bonded_on_chain)
	);
	let step = $derived(!hasOrg ? 1 : invites.length === 0 ? 2 : 3);

	async function loadInvites() {
		if (!auth.active || !auth.can(0x20)) return;
		const list = await apiGet<Invite[]>(soc.controlPlaneUrl, '/api/v1/orgs/invites');
		if (list) invites = list;
	}

	onMount(() => {
		void loadInvites();
		const t = setInterval(() => {
			void loadInvites();
			void auth.refresh(true);
		}, 3000);
		return () => clearInterval(t);
	});

	async function createOrg() {
		const name = orgName.trim();
		if (!name) return toast.push('Enter an organization name', 'error');
		busy = true;
		try {
			await wallet.signAndExecuteTransaction(buildCreateOrgTx(name));
			toast.push(`Organization "${name}" deployed on Sui`, 'success');
			orgName = '';
			await auth.refresh();
		} catch (e) {
			toast.push(e instanceof Error ? e.message : String(e), 'error');
		} finally {
			busy = false;
		}
	}

	async function joinWithCode() {
		const token = joinCode.trim();
		if (!token) return toast.push('Paste an invite code', 'error');
		busy = true;
		const res = await apiPost(soc.controlPlaneUrl, '/api/v1/orgs/member-invites/redeem', {
			token,
			account: wallet.address
		});
		busy = false;
		if (!res) return toast.push('Invite invalid, expired, or already used', 'error');
		toast.push('Joined organization', 'success');
		joinCode = '';
		await auth.refresh();
	}

	async function generate() {
		if (!auth.active) return;
		const count = Math.max(1, Math.min(500, Math.floor(Number(batch) || 1)));
		busy = true;
		try {
			const items = await generateInviteBatch(count);
			await wallet.signAndExecuteTransaction(
				buildCreateInvitesBulkTx(auth.active.org_id, items.map((i) => i.commitment), 0)
			);
			await apiPost(soc.controlPlaneUrl, '/api/v1/orgs/invites/bulk', {
				items: items.map(({ token, invite_hash_hex }) => ({ token, invite_hash_hex })),
				org_id: auth.active.org_id,
				org_name: auth.active.name,
				owner_address: wallet.address,
				package_id: THORIUM_PACKAGE_ID,
				ttl_hours: 72
			});
			toast.push(`Committed ${items.length} single-use codes`, 'success');
			await loadInvites();
		} catch (e) {
			toast.push(e instanceof Error ? e.message : String(e), 'error');
		} finally {
			busy = false;
		}
	}

	async function bondRedeemed() {
		if (!auth.active || redeemedPending.length === 0) return;
		busy = true;
		try {
			const tx = buildEnrollBatchWithInvitesTx(
				auth.active.org_id,
				redeemedPending.map((i) => ({
					preimageBytes: new TextEncoder().encode(i.token),
					deviceAddress: i.redeemed_sui_address!
				}))
			);
			await wallet.signAndExecuteTransaction(tx);
			await Promise.all(
				redeemedPending.map((i) =>
					apiPost(soc.controlPlaneUrl, '/api/v1/orgs/invites/bonded', { token: i.token })
				)
			);
			toast.push(`Bonded ${redeemedPending.length} endpoint(s) on-chain`, 'success');
			await loadInvites();
		} catch (e) {
			toast.push(e instanceof Error ? e.message : String(e), 'error');
		} finally {
			busy = false;
		}
	}

	function copyCodes() {
		void navigator.clipboard?.writeText(available.map((i) => i.token).join('\n'));
		toast.push(`Copied ${available.length} codes`, 'success');
	}

	function enrollCmd(token: string) {
		return `sudo thorium-agent --enroll ${token} --org-id ${auth.active?.org_id} --control-plane-url ${soc.controlPlaneUrl}`;
	}
</script>

<div class="wiz">
	<ol class="steps">
		<li class:on={step === 1} class:done={step > 1}>1 · Organization</li>
		<li class:on={step === 2} class:done={step > 2}>2 · Invite codes</li>
		<li class:on={step === 3}>3 · Enroll devices</li>
	</ol>

	{#if step === 1}
		<section class="panel card">
			<h2>Create or join an organization</h2>
			<p class="muted">
				No fleet data is shown until you belong to an organization. Create your own, or redeem an
				invite from an organization admin.
			</p>
			<div class="tabs">
				<button class="btn" class:btn-primary={tab === 'create'} onclick={() => (tab = 'create')}>
					Create organization
				</button>
				<button class="btn" class:btn-primary={tab === 'join'} onclick={() => (tab = 'join')}>
					Join with invite code
				</button>
			</div>
			{#if tab === 'create'}
				<div class="row">
					<input bind:value={orgName} placeholder="Organization name (e.g. Acme SecOps)" />
					<button class="btn btn-primary" disabled={busy} onclick={() => void createOrg()}>
						{busy ? 'Signing…' : 'Deploy organization contract'}
					</button>
				</div>
				<p class="muted">
					Seeds 4 group policies: Org Admins, SOC Responders, Internal Analysts, and Community
					Investigators (anonymized logs only).
				</p>
			{:else}
				<div class="row">
					<input class="mono" bind:value={joinCode} placeholder="thor_usr_…" />
					<button class="btn btn-primary" disabled={busy} onclick={() => void joinWithCode()}>
						Join organization
					</button>
				</div>
			{/if}
		</section>
	{:else if step === 2}
		<section class="panel card">
			<h2>Generate endpoint invite codes — {auth.active?.name}</h2>
			<p class="muted">
				Endpoints can only enroll with a unique single-use code. Only the SHA-256 commitment is
				stored on-chain.
			</p>
			<div class="row">
				<input type="number" min="1" max="500" class="num mono" bind:value={batch} />
				<button class="btn btn-primary" disabled={busy} onclick={() => void generate()}>
					{busy ? 'Signing…' : `Generate ${batch} code(s)`}
				</button>
			</div>
		</section>
	{:else}
		<section class="panel card">
			<h2>Enroll your first endpoint — {auth.active?.name}</h2>
			<p class="muted">
				Run the command on an endpoint. The console unlocks as soon as one device redeems a code
				({auth.active?.device_count ?? 0} enrolled).
			</p>
			{#if available[0]}
				<pre class="mono cmd">{enrollCmd(available[0].token)}</pre>
			{/if}
			<div class="row">
				<button class="btn" onclick={copyCodes} disabled={available.length === 0}>
					Copy all codes ({available.length})
				</button>
				<button class="btn" disabled={busy} onclick={() => void generate()}>Generate {batch} more</button>
				{#if redeemedPending.length > 0}
					<button class="btn btn-primary" disabled={busy} onclick={() => void bondRedeemed()}>
						Bond {redeemedPending.length} redeemed on-chain
					</button>
				{/if}
				<button class="btn" onclick={() => (auth.skipOnboarding = true)}>Skip for now</button>
			</div>
			<div class="list">
				{#each invites as i}
					<div class="item mono">
						<span>{i.token}</span>
						<span class="muted">
							{i.bonded_on_chain
								? 'bonded'
								: i.redeemed_by_host
									? `redeemed by ${i.redeemed_by_host}`
									: 'unused'}
						</span>
					</div>
				{/each}
			</div>
		</section>
	{/if}
</div>

<style>
	.wiz { max-width: 820px; margin: 0 auto; display: flex; flex-direction: column; gap: 16px; }
	.steps { display: flex; gap: 8px; list-style: none; font-size: 0.78rem; }
	.steps li { flex: 1; padding: 8px 10px; border-radius: 6px; border: 1px solid var(--border-color); color: var(--text-secondary); }
	.steps li.on { border-color: var(--accent-primary); color: var(--text-primary); }
	.steps li.done { color: var(--success); }
	.card { padding: 18px; display: flex; flex-direction: column; gap: 12px; }
	.card h2 { font-size: 1rem; }
	.muted { color: var(--text-secondary); font-size: 0.82rem; }
	.row, .tabs { display: flex; gap: 8px; flex-wrap: wrap; align-items: center; }
	input { flex: 1; min-width: 220px; background: var(--bg-primary); border: 1px solid var(--border-color); color: var(--text-primary); padding: 8px 10px; border-radius: 6px; font-size: 0.84rem; }
	input.num { flex: 0 0 90px; min-width: 0; }
	.cmd { background: var(--bg-primary); border: 1px solid var(--border-color); border-radius: 6px; padding: 10px; font-size: 0.76rem; overflow-x: auto; }
	.list { display: flex; flex-direction: column; gap: 4px; max-height: 220px; overflow-y: auto; }
	.item { display: flex; justify-content: space-between; gap: 12px; font-size: 0.74rem; padding: 6px 8px; background: var(--bg-primary); border: 1px solid var(--border-color); border-radius: 6px; }
</style>

