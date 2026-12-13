<script lang="ts">
	import { onMount } from 'svelte';
	import { wallet } from '$lib/wallet.svelte';
	import { auth, PERM } from '$lib/auth.svelte';
	import { soc } from '$lib/soc.svelte';
	import { apiGet, apiPost } from '$lib/api';
	import { generateInviteBatch } from '$lib/invites';
	import { toast } from '$lib/toast.svelte';
	import PageHeader from '$lib/components/PageHeader.svelte';

	interface Group {
		group_id: number;
		name: string;
		anonymized_only: boolean;
		permissions_bitmask: number;
		is_system: boolean;
	}
	interface Member {
		account: string;
		alias: string;
		group_id: number;
		joined_unix: number;
	}
	interface IamDoc {
		org: { org_id: string; name: string; owner: string; admins: string[]; groups: Group[]; members: Member[] };
		viewer_role: string;
	}
	interface MemberInvite {
		token: string;
		group_name: string;
		anonymized_only: boolean;
		expires_unix: number;
		redeemed_by: string | null;
	}
	interface AuditEntry {
		id: string;
		timestamp_unix: number;
		org_id: string;
		actor: string;
		action: string;
		target: string;
		detail: string;
	}

	const PERMS: Array<[number, string, boolean]> = [
		[PERM.VIEW, 'View telemetry', false],
		[PERM.NOTES, 'Add case notes', false],
		[PERM.TRIAGE, 'Triage cases', false],
		[PERM.LIVE_RESPONSE, 'Live response (kill / isolate)', true],
		[PERM.MANAGE_DETECTION, 'Manage rules & lists', true],
		[PERM.MANAGE_FLEET, 'Manage fleet & invites', true],
		[PERM.MANAGE_USERS, 'Manage users & policies', true]
	];

	let tab = $state<'overview' | 'users' | 'groups' | 'audit'>('overview');
	let iam = $state<IamDoc | null>(null);
	let invites = $state<MemberInvite[]>([]);
	let auditLog = $state<AuditEntry[]>([]);
	let newAdmin = $state('');
	let memberAddr = $state('');
	let memberAlias = $state('');
	let memberGroup = $state(3);
	let inviteGroup = $state(4);
	let inviteCount = $state(1);
	let editing = $state<Group | null>(null);

	let orgId = $derived(auth.active?.org_id ?? '');
	let canUsers = $derived(auth.can(PERM.MANAGE_USERS));
	let isOwner = $derived(auth.can(PERM.MANAGE_ADMINS));

	async function load() {
		if (!orgId) return;
		const doc = await apiGet<IamDoc>(soc.controlPlaneUrl, `/api/v1/orgs/${orgId}/iam`);
		if (doc) iam = doc;
		const list = await apiGet<MemberInvite[]>(soc.controlPlaneUrl, '/api/v1/orgs/member-invites');
		if (list) invites = list;
		const audit = await apiGet<AuditEntry[]>(soc.controlPlaneUrl, `/api/v1/orgs/${orgId}/audit`);
		if (audit) auditLog = audit;
	}

	onMount(() => {
		void load();
	});

	$effect(() => {
		if (orgId) void load();
	});

	async function post(path: string, body: unknown, okMsg: string) {
		const res = await apiPost(soc.controlPlaneUrl, path, body);
		if (!res) return toast.push('Rejected by control plane (permission or validation)', 'error');
		toast.push(okMsg, 'success');
		await load();
	}

	const groupName = (id: number) => iam?.org.groups.find((g) => g.group_id === id)?.name ?? `#${id}`;

	async function createInvites() {
		const group = iam?.org.groups.find((g) => g.group_id === inviteGroup);
		if (!group) return;
		const items = await generateInviteBatch(Math.max(1, Math.min(50, inviteCount)), 'thor_usr_');
		for (const i of items) {
			await apiPost(soc.controlPlaneUrl, '/api/v1/orgs/member-invites', {
				token: i.token,
				invite_hash_hex: i.invite_hash_hex,
				org_id: orgId,
				group_id: inviteGroup,
				ttl_hours: 72
			});
		}
		void navigator.clipboard?.writeText(items.map((i) => i.token).join('\n'));
		toast.push(`Created ${items.length} ${group.name} invite(s) — copied to clipboard`, 'success');
		await load();
	}

	function startNewGroup() {
		editing = { group_id: 0, name: '', anonymized_only: false, permissions_bitmask: PERM.VIEW, is_system: false };
	}

	function togglePerm(bit: number) {
		if (!editing) return;
		editing = { ...editing, permissions_bitmask: editing.permissions_bitmask ^ bit };
	}

	function setAnon(v: boolean) {
		if (!editing) return;
		let mask = editing.permissions_bitmask;
		if (v) mask &= PERM.VIEW | PERM.NOTES | PERM.TRIAGE;
		editing = { ...editing, anonymized_only: v, permissions_bitmask: mask };
	}

	async function saveGroup() {
		if (!editing || !editing.name.trim()) return toast.push('Group needs a name', 'error');
		await post(`/api/v1/orgs/${orgId}/groups`, editing, 'Group policy saved');
		editing = null;
	}

	const sample = {
		host: 'prod-db-01',
		actor: 'jakub',
		summary: 'exec /home/jakub/payload on prod-db-01 from 10.0.4.12 → 185.220.101.4'
	};
	let preview = $derived(
		editing?.anonymized_only
			? {
					host: 'node-7c91e2',
					actor: 'subject-a41b09',
					summary: 'exec /home/[redacted]/payload on node-7c91e2 from [internal-ip] → 185.220.101.4'
				}
			: sample
	);
</script>

<div class="stack">
	<PageHeader
		title="Organization & Access"
		subtitle="Admins, users, and the group policy engine — including anonymized community investigators"
	/>

	{#if !canUsers && !iam}
		<section class="panel card"><p class="muted">Your role does not include user management.</p></section>
	{:else}
		<div class="tabs">
			{#each [['overview', 'Overview & admins'], ['users', 'Users & investigators'], ['groups', 'Group policy engine'], ['audit', `Audit log (${auditLog.length})`]] as [id, label]}
				<button class="btn" class:btn-primary={tab === id} onclick={() => (tab = id as typeof tab)}>
					{label}
				</button>
			{/each}
		</div>

		{#if tab === 'overview' && iam}
			<section class="panel card">
				<h2>{iam.org.name}</h2>
				<div class="mono sub">{iam.org.org_id}</div>
				<div class="kv"><span>Owner</span><code class="mono">{iam.org.owner}</code></div>
				<div class="kv"><span>Your role</span><strong>{iam.viewer_role}</strong></div>
				<h3>Delegated admins ({iam.org.admins.length})</h3>
				{#each iam.org.admins as a}
					<div class="item">
						<code class="mono">{a}</code>
						{#if isOwner}
							<button class="btn btn-danger" onclick={() => void post(`/api/v1/orgs/${orgId}/admins`, { account: a, add: false }, 'Admin revoked')}>
								Revoke
							</button>
						{/if}
					</div>
				{/each}
				{#if isOwner}
					<div class="row">
						<input class="mono" bind:value={newAdmin} placeholder="0x… wallet address" />
						<button class="btn btn-primary" onclick={() => { void post(`/api/v1/orgs/${orgId}/admins`, { account: newAdmin.trim(), add: true }, 'Admin added'); newAdmin = ''; }}>
							Add admin
						</button>
					</div>
				{:else}
					<p class="muted">Only the owner can manage admins.</p>
				{/if}
			</section>
		{:else if tab === 'users' && iam}
			<section class="panel card">
				<h2>Members ({iam.org.members.length})</h2>
				{#each iam.org.members as m}
					<div class="item">
						<div>
							<code class="mono">{m.account}</code>
							<div class="sub">{m.alias || '—'} · {groupName(m.group_id)}</div>
						</div>
						{#if canUsers}
							<div class="row">
								<select
									value={m.group_id}
									onchange={(e) => void post(`/api/v1/orgs/${orgId}/members`, { account: m.account, group_id: Number(e.currentTarget.value) }, 'Group changed')}
								>
									{#each iam.org.groups as g}<option value={g.group_id}>{g.name}</option>{/each}
								</select>
								<button class="btn btn-danger" onclick={() => void post(`/api/v1/orgs/${orgId}/members`, { account: m.account, group_id: m.group_id, remove: true }, 'Member removed')}>
									Remove
								</button>
							</div>
						{/if}
					</div>
				{:else}
					<p class="muted">No members yet besides owner/admins.</p>
				{/each}
				{#if canUsers}
					<h3>Add by wallet address</h3>
					<div class="row">
						<input class="mono" bind:value={memberAddr} placeholder="0x… wallet address" />
						<input bind:value={memberAlias} placeholder="Alias (optional)" />
						<select bind:value={memberGroup}>
							{#each iam.org.groups as g}<option value={g.group_id}>{g.name}</option>{/each}
						</select>
						<button class="btn btn-primary" onclick={() => { void post(`/api/v1/orgs/${orgId}/members`, { account: memberAddr.trim(), alias: memberAlias, group_id: memberGroup }, 'Member added'); memberAddr = ''; memberAlias = ''; }}>
							Add
						</button>
					</div>
					<h3>Invite codes (users & community investigators)</h3>
					<div class="row">
						<select bind:value={inviteGroup}>
							{#each iam.org.groups as g}
								<option value={g.group_id}>{g.name}{g.anonymized_only ? ' (anonymized)' : ''}</option>
							{/each}
						</select>
						<input type="number" min="1" max="50" class="num" bind:value={inviteCount} />
						<button class="btn btn-primary" onclick={() => void createInvites()}>Create & copy</button>
					</div>
					{#each invites as i}
						<div class="item mono">
							<span>{i.token}</span>
							<span class="sub">{i.group_name}{i.anonymized_only ? ' · anonymized' : ''} · {i.redeemed_by ? `used by ${i.redeemed_by.slice(0, 10)}…` : 'unused'}</span>
						</div>
					{/each}
				{/if}
			</section>
		{:else if tab === 'groups' && iam}
			<section class="panel card">
				<div class="row between">
					<h2>Groups ({iam.org.groups.length})</h2>
					{#if canUsers}<button class="btn btn-primary" onclick={startNewGroup}>+ New group</button>{/if}
				</div>
				{#each iam.org.groups as g}
					<div class="item">
						<div>
							<strong>{g.name}</strong>
							<div class="sub mono">
								{g.anonymized_only ? 'ANONYMIZED' : 'full visibility'} · mask 0x{g.permissions_bitmask.toString(16)}
							</div>
						</div>
						{#if canUsers && !(g.is_system && g.group_id === 1)}
							<button class="btn" onclick={() => (editing = { ...g })}>Edit</button>
						{/if}
					</div>
				{/each}
			</section>

			{#if editing}
				<section class="panel card">
					<h2>{editing.group_id === 0 ? 'New group' : `Edit ${editing.name}`}</h2>
					<input bind:value={editing.name} placeholder="Group name" />
					<label class="check">
						<input type="checkbox" checked={editing.anonymized_only} onchange={(e) => setAnon(e.currentTarget.checked)} />
						<span>Anonymized logs only (hostnames, internal IPs, users and paths redacted server-side)</span>
					</label>
					{#each PERMS as [bit, label, privileged]}
						<label class="check">
							<input
								type="checkbox"
								checked={(editing.permissions_bitmask & bit) !== 0}
								disabled={editing.anonymized_only && privileged}
								onchange={() => togglePerm(bit)}
							/>
							<span>{label}{privileged && editing.anonymized_only ? ' — not allowed for anonymized groups' : ''}</span>
						</label>
					{/each}
					<h3>Redaction preview</h3>
					<pre class="mono prev">host:    {preview.host}
actor:   {preview.actor}
summary: {preview.summary}</pre>
					<div class="row">
						<button class="btn btn-primary" onclick={() => void saveGroup()}>Save policy</button>
						<button class="btn" onclick={() => (editing = null)}>Cancel</button>
					</div>
				</section>
			{/if}
		{:else if tab === 'audit'}
			<section class="panel card">
				<h2>Organization Audit Log ({auditLog.length})</h2>
				{#if auditLog.length === 0}
					<p class="muted">No audit events recorded yet for this organization.</p>
				{:else}
					{#each auditLog as entry}
						<div class="item">
							<div>
								<strong class="mono">{entry.action}</strong> · <span class="mono">{entry.target}</span>
								<div class="sub">{entry.detail} · by <span class="mono">{entry.actor.slice(0, 12)}…</span></div>
							</div>
							<span class="sub mono">{new Date(entry.timestamp_unix * 1000).toISOString().replace('T', ' ').slice(0, 19)}</span>
						</div>
					{/each}
				{/if}
			</section>
		{/if}
	{/if}
</div>

<style>
	.stack { display: flex; flex-direction: column; gap: 16px; }
	.card { padding: 18px; display: flex; flex-direction: column; gap: 10px; }
	.card h2 { font-size: 1rem; }
	.card h3 { font-size: 0.74rem; text-transform: uppercase; color: var(--text-secondary); margin-top: 8px; }
	.tabs, .row { display: flex; gap: 8px; flex-wrap: wrap; align-items: center; }
	.between { justify-content: space-between; }
	.muted, .sub { color: var(--text-secondary); font-size: 0.78rem; word-break: break-all; }
	.kv { display: flex; justify-content: space-between; gap: 12px; font-size: 0.82rem; border-bottom: 1px solid var(--border-color); padding-bottom: 6px; }
	.item { display: flex; justify-content: space-between; align-items: center; gap: 12px; flex-wrap: wrap; padding: 8px 10px; background: var(--bg-primary); border: 1px solid var(--border-color); border-radius: 6px; font-size: 0.8rem; }
	input:not([type='checkbox']), select { background: var(--bg-primary); border: 1px solid var(--border-color); color: var(--text-primary); padding: 7px 10px; border-radius: 6px; font-size: 0.82rem; }
	input.num { width: 80px; }
	.check { display: flex; gap: 8px; align-items: center; font-size: 0.82rem; }
	.prev { background: var(--bg-primary); border: 1px solid var(--border-color); border-radius: 6px; padding: 10px; font-size: 0.76rem; white-space: pre-wrap; }
</style>

