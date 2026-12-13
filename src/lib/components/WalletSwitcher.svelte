<script lang="ts">
	import { wallet, STRICT_OWNERSHIP_GATE } from '$lib/wallet.svelte';
	import { toast } from '$lib/toast.svelte';

	let open = $state(false);
	let showAddForm = $state(false);
	let newLabel = $state('');
	let newAddress = $state('');

	function short(addr: string): string {
		return addr.length > 14 ? `${addr.slice(0, 6)}...${addr.slice(-4)}` : addr;
	}

	async function copyAddress(addr: string, e: MouseEvent) {
		e.stopPropagation();
		try {
			await navigator.clipboard.writeText(addr);
			toast.push(`Copied ${short(addr)}`, 'info');
		} catch {
			toast.push('Clipboard copy failed', 'error');
		}
	}

	function handleAddLocal(e: SubmitEvent) {
		e.preventDefault();
		wallet.addLocalWallet(newLabel, newAddress, true);
		newLabel = '';
		newAddress = '';
		showAddForm = false;
		open = false;
	}
</script>

<div class="ws-wrap">
	<button
		type="button"
		class="btn mono ws-trigger"
		onclick={() => (open = !open)}
		title="Switch wallet or add test account ({wallet.address})"
	>
		{#if wallet.isLocal}
			<span class="pill-tag">TEST</span>
		{:else}
			<img src={wallet.slushIcon} alt="" width="14" height="14" class="ws-icon" />
		{/if}
		<span class="ws-label">{wallet.isLocal ? wallet.activeLabel : wallet.shortAddress}</span>
		{#if wallet.isLocal}
			<span class="ws-sub">{wallet.shortAddress}</span>
		{/if}
		<span class="ws-caret">▾</span>
	</button>

	{#if open}
		<!-- svelte-ignore a11y_click_events_have_key_events -->
		<!-- svelte-ignore a11y_no_static_element_interactions -->
		<div class="ws-backdrop" onclick={() => (open = false)}></div>
		<div class="ws-menu">
			<div class="ws-head">
				<span>Wallets &amp; Accounts ({wallet.allAccounts.length})</span>
				{#if !STRICT_OWNERSHIP_GATE}
					<button
						type="button"
						class="ws-link"
						onclick={() => (showAddForm = !showAddForm)}
					>
						{showAddForm ? 'Cancel' : '+ Add Test Wallet'}
					</button>
				{/if}
			</div>

			{#if !STRICT_OWNERSHIP_GATE && showAddForm}
				<form class="ws-add-form" onsubmit={handleAddLocal}>
					<input
						type="text"
						bind:value={newLabel}
						placeholder="Label (e.g. Community Investigator)"
						required
					/>
					<input
						type="text"
						class="mono"
						bind:value={newAddress}
						placeholder="Optional 0x... address (blank = auto-generate)"
					/>
					<button type="submit" class="btn btn-primary ws-submit">
						Create &amp; Switch
					</button>
				</form>
			{/if}

			<div class="ws-list">
				{#each wallet.allAccounts as acc}
					{@const active = acc.address === wallet.address}
					<div class="ws-item" class:active>
						<button
							type="button"
							class="ws-select"
							onclick={() => {
								wallet.selectAccount(acc.address);
								open = false;
							}}
						>
							<div class="ws-row-top">
								<span class="ws-name">{acc.label}</span>
								<span class="ws-src" class:local={acc.source === 'local'}>
									{acc.source === 'local' ? 'Test' : acc.walletName ?? 'Sui'}
								</span>
							</div>
							<div class="ws-addr mono">{short(acc.address)}</div>
						</button>
						<div class="ws-item-actions">
							<button
								type="button"
								class="ws-icon-btn"
								title="Copy full Sui address"
								onclick={(e) => void copyAddress(acc.address, e)}
							>
								⧉
							</button>
							{#if acc.source === 'local'}
								<button
									type="button"
									class="ws-icon-btn danger"
									title="Remove local test wallet"
									onclick={(e) => {
										e.stopPropagation();
										wallet.removeLocalWallet(acc.address);
									}}
								>
									×
								</button>
							{/if}
						</div>
					</div>
				{/each}
			</div>

			<div class="ws-footer">
				<div class="ws-connect-row">
					{#each wallet.wallets as w}
						<button
							type="button"
							class="btn ws-small-btn"
							disabled={wallet.connecting}
							onclick={async () => {
								await wallet.connect(w.name);
								open = false;
							}}
						>
							Connect {w.name}
						</button>
					{/each}
				</div>
				<button
					type="button"
					class="btn ws-signout"
					onclick={() => {
						open = false;
						void wallet.disconnect();
					}}
				>
					Sign Out
				</button>
			</div>
		</div>
	{/if}
</div>

<style>
	.ws-wrap {
		position: relative;
	}
	.ws-trigger {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		font-size: 0.78rem;
	}
	.ws-icon {
		border-radius: 3px;
	}
	.pill-tag {
		font-size: 0.62rem;
		font-weight: 700;
		padding: 1px 5px;
		border-radius: 4px;
		background: rgba(245, 158, 11, 0.16);
		color: #f59e0b;
	}
	.ws-label {
		max-width: 120px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.ws-sub {
		color: var(--text-secondary);
		font-size: 0.72rem;
	}
	.ws-caret {
		font-size: 0.7rem;
		color: var(--text-secondary);
	}
	.ws-backdrop {
		position: fixed;
		inset: 0;
		z-index: 90;
	}
	.ws-menu {
		position: absolute;
		right: 0;
		top: calc(100% + 6px);
		width: 310px;
		background: var(--bg-secondary);
		border: 1px solid var(--border-color);
		border-radius: 8px;
		box-shadow: 0 16px 40px rgba(0, 0, 0, 0.5);
		z-index: 100;
		display: flex;
		flex-direction: column;
		overflow: hidden;
	}
	.ws-head {
		display: flex;
		justify-content: space-between;
		align-items: center;
		padding: 10px 12px;
		border-bottom: 1px solid var(--border-color);
		font-size: 0.76rem;
		font-weight: 600;
		color: var(--text-secondary);
	}
	.ws-link {
		background: transparent;
		border: none;
		color: var(--accent-primary);
		font-size: 0.74rem;
		font-weight: 600;
		cursor: pointer;
	}
	.ws-add-form {
		padding: 10px 12px;
		border-bottom: 1px solid var(--border-color);
		background: var(--bg-primary);
		display: flex;
		flex-direction: column;
		gap: 7px;
	}
	.ws-add-form input {
		background: var(--bg-secondary);
		border: 1px solid var(--border-color);
		border-radius: 5px;
		padding: 6px 8px;
		color: var(--text-primary);
		font-size: 0.76rem;
	}
	.ws-submit {
		font-size: 0.76rem;
		padding: 6px 10px;
	}
	.ws-list {
		max-height: 240px;
		overflow-y: auto;
		padding: 6px;
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.ws-item {
		display: flex;
		align-items: center;
		gap: 4px;
		border-radius: 6px;
		border: 1px solid transparent;
		background: var(--bg-primary);
	}
	.ws-item.active {
		border-color: var(--accent-primary);
		background: var(--bg-tertiary);
	}
	.ws-select {
		flex: 1;
		min-width: 0;
		background: transparent;
		border: none;
		padding: 7px 8px;
		text-align: left;
		color: var(--text-primary);
		cursor: pointer;
	}
	.ws-row-top {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 6px;
	}
	.ws-name {
		font-size: 0.8rem;
		font-weight: 600;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.ws-src {
		font-size: 0.64rem;
		padding: 1px 5px;
		border-radius: 4px;
		background: rgba(59, 130, 246, 0.14);
		color: var(--accent-primary);
	}
	.ws-src.local {
		background: rgba(245, 158, 11, 0.14);
		color: #f59e0b;
	}
	.ws-addr {
		font-size: 0.7rem;
		color: var(--text-secondary);
		margin-top: 2px;
	}
	.ws-item-actions {
		display: flex;
		align-items: center;
		padding-right: 6px;
		gap: 2px;
	}
	.ws-icon-btn {
		background: transparent;
		border: none;
		color: var(--text-secondary);
		font-size: 0.86rem;
		padding: 3px 5px;
		border-radius: 4px;
		cursor: pointer;
	}
	.ws-icon-btn:hover {
		background: var(--bg-secondary);
		color: var(--text-primary);
	}
	.ws-icon-btn.danger:hover {
		color: var(--danger);
	}
	.ws-footer {
		padding: 8px 10px;
		border-top: 1px solid var(--border-color);
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	.ws-connect-row {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
	}
	.ws-small-btn {
		flex: 1;
		font-size: 0.72rem;
		padding: 5px 8px;
	}
	.ws-signout {
		width: 100%;
		font-size: 0.74rem;
		padding: 5px 8px;
		color: var(--text-secondary);
	}
</style>

