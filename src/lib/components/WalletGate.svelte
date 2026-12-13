<script lang="ts">
	import { wallet, STRICT_OWNERSHIP_GATE } from '$lib/wallet.svelte';
	import { auth } from '$lib/auth.svelte';
	import { SUI_NETWORK, ACCESS_REGISTRY_ID } from '$lib/sui';

	const functionalities = [
		{
			title: 'Kernel eBPF LSM Enforcement',
			detail: 'Pre-execution binary hashing (bpf_ima_file_hash), ptrace/module blocking, and cgroup egress host isolation (-EPERM).'
		},
		{
			title: 'Live WebSocket & Process Tree',
			detail: 'Per-VM real-time telemetry streaming with ppid → pid aggregation, ancestor chains, and one-click Kill PID / Quarantine.'
		},
		{
			title: 'SIEM, Correlation & OSV CVEs',
			detail: 'THOR-001..005 rule engine, sliding-window SSH brute-force detection, UDP syslog ingestion, and live OSV vulnerability sync.'
		},
		{
			title: 'zkVM 108-Byte Attestation',
			detail: 'Privacy-preserving BehavioralEvidence proving (108-byte PublicAttestation) anchored to Sui GlobalRegistry & VerifierConfig.'
		},
		{
			title: 'On-Chain Org & Invite Bonding',
			detail: 'Create an on-chain Organization contract, issue endpoint invite tokens, and bond host identities with OrgAdminCap.'
		},
		{
			title: 'Cross-OS Endpoint Fleet',
			detail: 'Linux eBPF, Windows ETW/WFP, macOS Endpoint Security, and BSD/illumos inventory, posture checks, and live diagnostics.'
		}
	];

	const roadmap = [
		{
			phase: 'Phase 1 · HA Data & Identity',
			status: 'Next',
			items: 'PostgreSQL + ClickHouse SIEM indexing, native TLS 1.3/mTLS, OIDC/SAML SSO, and multi-tenant RBAC.'
		},
		{
			phase: 'Phase 2 · Production zkVM & Mainnet',
			status: 'Planned',
			items: 'Full SP1 Groth16 proving (--features sp1), prover-pool mTLS, nullifier replay protection, and Sui mainnet deployment.'
		},
		{
			phase: 'Phase 3 · Detection & SOAR',
			status: 'Planned',
			items: 'Runtime Sigma YAML hot-reload, dynamic eBPF allow/block map sync, and Slack/Jira/PagerDuty SOAR connectors.'
		},
		{
			phase: 'Phase 4 · Multi-OS & Compliance QA',
			status: 'Planned',
			items: 'Signed .rpm/.deb/.msi/.pkg installers, Windows/macOS/BSD VM validation, Playwright E2E, and CIS/SOC2 audit exports.'
		}
	];
</script>

<div class="gate-wrap">
	<section class="panel hero">
		<div class="hero-left">
			<img src="/thorium-logo.svg" alt="Thorium" width="52" height="52" />
			<div>
				<div class="eyebrow mono">SUI {SUI_NETWORK.toUpperCase()} · ZERO-KNOWLEDGE XDR &amp; SIEM</div>
				<h1>Connect your Sui Wallet to enter Thorium</h1>
				<p class="vision">
					<strong>Vision:</strong> Autonomous endpoint defense that stops threats inside the kernel,
					proves malicious behavior in zero knowledge without exposing host secrets, and binds every
					device to your organization’s on-chain security policy.
				</p>
			</div>
		</div>

		<div class="hero-actions">
			{#if !wallet.connected}
				<button
					class="btn btn-primary slush-btn"
					disabled={wallet.connecting}
					onclick={() => void wallet.connectSlush()}
				>
					<img src={wallet.slushIcon} alt="" width="18" height="18" class="slush-icon" />
					<span>{wallet.connecting ? 'Connecting Slush...' : 'Sign in with Slush'}</span>
				</button>
				{#each wallet.wallets.filter((w) => !w.name.toLowerCase().includes('slush')) as w}
					<button
						class="btn"
						disabled={wallet.connecting}
						onclick={() => void wallet.connect(w.name)}
					>
						Connect {w.name}
					</button>
				{/each}
				{#if !STRICT_OWNERSHIP_GATE}
					{#if wallet.localWallets.length > 0}
						<div class="local-row">
							{#each wallet.localWallets as lw}
								<button
									class="btn mono"
									onclick={() => wallet.selectAccount(lw.address)}
								>
									{lw.label} ({lw.address.slice(0, 6)}...{lw.address.slice(-4)})
								</button>
							{/each}
						</div>
					{/if}
					<button
						class="btn"
						onclick={() =>
							wallet.addLocalWallet(`Test Wallet ${wallet.localWallets.length + 1}`, undefined, true)}
					>
						+ Quick Test Wallet
					</button>
				{/if}
			{:else if STRICT_OWNERSHIP_GATE && !wallet.ownershipVerified}
				<div class="gate-notice">
					<div class="gate-title">Verify Wallet Ownership</div>
					<div class="gate-sub mono">{wallet.address}</div>
					<p class="gate-desc">
						Sign a personal message in your Sui wallet to prove you own this address before entering
						Thorium on Sui {SUI_NETWORK}.
					</p>
					<div class="gate-btn-row">
						<button
							class="btn btn-primary"
							disabled={wallet.verifying}
							onclick={() => void wallet.verifyOwnership()}
						>
							{wallet.verifying ? 'Waiting for signature...' : 'Sign to Verify Ownership'}
						</button>
						<button class="btn" onclick={() => void wallet.disconnect()}>Sign Out</button>
					</div>
				</div>
			{:else if STRICT_OWNERSHIP_GATE && auth.allowlistChecking}
				<div class="gate-notice">
					<div class="gate-title">Checking Contract Allowlist...</div>
					<div class="gate-sub mono">{wallet.address}</div>
				</div>
			{:else if STRICT_OWNERSHIP_GATE && auth.allowlistChecked && !auth.allowlisted}
				<div class="gate-notice denied">
					<div class="gate-title">Access Restricted (Sui {SUI_NETWORK})</div>
					<div class="gate-sub mono">{wallet.address}</div>
					<p class="gate-desc">
						{auth.allowlistReason ??
							'Only owners of addresses added to the on-chain AccessRegistry contract can access Thorium.'}
					</p>
					{#if ACCESS_REGISTRY_ID}
						<div class="gate-contract mono">Contract: {ACCESS_REGISTRY_ID}</div>
					{/if}
					<div class="gate-btn-row">
						<button
							class="btn btn-primary"
							disabled={auth.allowlistChecking}
							onclick={() => void auth.refresh()}
						>
							Re-check Access
						</button>
						<button class="btn" onclick={() => void wallet.disconnect()}>Sign Out</button>
					</div>
				</div>
			{/if}
			{#if wallet.lastError}
				<div class="err-msg mono">{wallet.lastError}</div>
			{/if}
		</div>
	</section>

	<section class="section">
		<h2>Core Functionalities</h2>
		<div class="grid-3">
			{#each functionalities as fn}
				<div class="panel card">
					<h3>{fn.title}</h3>
					<p>{fn.detail}</p>
				</div>
			{/each}
		</div>
	</section>

	<section class="section">
		<h2>Enterprise Roadmap</h2>
		<div class="grid-2">
			{#each roadmap as step}
				<div class="panel card">
					<div class="step-head">
						<h3>{step.phase}</h3>
						<span class="phase-pill mono">{step.status}</span>
					</div>
					<p>{step.items}</p>
				</div>
			{/each}
		</div>
	</section>
</div>

<style>
	.gate-wrap {
		display: flex;
		flex-direction: column;
		gap: 22px;
		max-width: 1120px;
		margin: 0 auto;
	}
	.hero {
		padding: 24px;
		display: flex;
		justify-content: space-between;
		align-items: center;
		flex-wrap: wrap;
		gap: 20px;
	}
	.hero-left {
		display: flex;
		align-items: flex-start;
		gap: 16px;
		max-width: 720px;
	}
	.eyebrow {
		font-size: 0.72rem;
		color: var(--accent-primary);
		font-weight: 600;
		letter-spacing: 0.05em;
		margin-bottom: 4px;
	}
	.hero h1 {
		font-size: 1.3rem;
		margin-bottom: 8px;
	}
	.vision {
		font-size: 0.86rem;
		color: var(--text-secondary);
		line-height: 1.5;
	}
	.vision strong {
		color: var(--text-primary);
	}
	.hero-actions {
		display: flex;
		flex-direction: column;
		align-items: flex-end;
		gap: 8px;
	}
	.local-row {
		display: flex;
		flex-wrap: wrap;
		justify-content: flex-end;
		gap: 6px;
		max-width: 340px;
	}
	.slush-btn {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		padding: 9px 16px;
		font-weight: 600;
	}
	.slush-icon {
		border-radius: 4px;
	}
	.err-msg {
		font-size: 0.74rem;
		color: var(--danger);
		max-width: 280px;
		text-align: right;
	}
	.gate-notice {
		display: flex;
		flex-direction: column;
		gap: 8px;
		max-width: 380px;
		padding: 14px;
		border-radius: 8px;
		border: 1px solid var(--border-color);
		background: var(--bg-primary);
	}
	.gate-notice.denied {
		border-color: rgba(239, 68, 68, 0.45);
		background: rgba(239, 68, 68, 0.08);
	}
	.gate-title {
		font-size: 0.9rem;
		font-weight: 600;
	}
	.gate-sub {
		font-size: 0.72rem;
		color: var(--text-secondary);
		word-break: break-all;
	}
	.gate-desc {
		font-size: 0.78rem;
		color: var(--text-secondary);
		line-height: 1.45;
	}
	.gate-contract {
		font-size: 0.68rem;
		color: var(--text-secondary);
		word-break: break-all;
	}
	.gate-btn-row {
		display: flex;
		gap: 8px;
		flex-wrap: wrap;
	}
	.section {
		display: flex;
		flex-direction: column;
		gap: 10px;
	}
	.section h2 {
		font-size: 0.88rem;
		text-transform: uppercase;
		letter-spacing: 0.05em;
		color: var(--text-secondary);
	}
	.grid-3 {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(280px, 1fr));
		gap: 12px;
	}
	.grid-2 {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(360px, 1fr));
		gap: 12px;
	}
	.card {
		padding: 16px;
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	.card h3 {
		font-size: 0.92rem;
	}
	.card p {
		font-size: 0.8rem;
		color: var(--text-secondary);
		line-height: 1.45;
	}
	.step-head {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 8px;
	}
	.phase-pill {
		font-size: 0.68rem;
		padding: 2px 7px;
		border-radius: 4px;
		background: rgba(59, 130, 246, 0.14);
		color: var(--accent-primary);
	}
</style>

