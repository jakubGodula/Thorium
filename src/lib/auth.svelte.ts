import { wallet, STRICT_OWNERSHIP_GATE } from '$lib/wallet.svelte';
import { fetchOwnedOrgs, checkAddressAllowlisted } from '$lib/sui';
import { scope } from '$lib/scope';
import { apiGet, apiPost } from '$lib/api';
import { soc } from '$lib/soc.svelte';

export const PERM = {
	VIEW: 0x01,
	NOTES: 0x02,
	TRIAGE: 0x04,
	LIVE_RESPONSE: 0x08,
	MANAGE_DETECTION: 0x10,
	MANAGE_FLEET: 0x20,
	MANAGE_USERS: 0x40,
	MANAGE_ADMINS: 0x80
} as const;

export interface OrgSummary {
	org_id: string;
	name: string;
	role: string;
	permissions_bitmask: number;
	anonymized_only: boolean;
	device_count: number;
}

const ACTIVE_KEY = 'thorium_active_org';

class AuthStore {
	orgs = $state<OrgSummary[]>([]);
	activeOrgId = $state('');
	loading = $state(false);
	loaded = $state(false);
	skipOnboarding = $state(false);
	controlPlaneReachable = $state(true);
	allowlistChecking = $state(false);
	allowlistChecked = $state(false);
	allowlisted = $state(false);
	allowlistReason = $state<string | null>(null);

	active = $derived(this.orgs.find((o) => o.org_id === this.activeOrgId) ?? null);
	anonymized = $derived(this.active?.anonymized_only ?? false);
	role = $derived(this.active?.role ?? '');
	hasAccess = $derived(
		wallet.connected &&
			(!STRICT_OWNERSHIP_GATE ||
				(wallet.ownershipVerified &&
					wallet.verifiedAddress === wallet.address &&
					this.allowlistChecked &&
					this.allowlisted))
	);

	can(perm: number): boolean {
		return ((this.active?.permissions_bitmask ?? 0) & perm) === perm;
	}

	needsOnboarding = $derived(
		this.loaded &&
			(this.orgs.length === 0 ||
				(this.active !== null &&
					this.can(PERM.MANAGE_FLEET) &&
					this.active.device_count === 0 &&
					!this.skipOnboarding))
	);

	reset() {
		this.orgs = [];
		this.activeOrgId = '';
		this.loaded = false;
		this.allowlistChecking = false;
		this.allowlistChecked = false;
		this.allowlisted = false;
		this.allowlistReason = null;
		scope.orgId = '';
		scope.account = '';
		soc.clearData();
	}

	selectOrg(orgId: string) {
		this.activeOrgId = orgId;
		scope.orgId = orgId;
		scope.account = wallet.address;
		this.skipOnboarding = false;
		if (typeof localStorage !== 'undefined') localStorage.setItem(ACTIVE_KEY, orgId);
		soc.clearData();
		void soc.syncFromControlPlane();
	}

	private clearUnverifiedState() {
		this.orgs = [];
		this.activeOrgId = '';
		this.allowlistChecked = false;
		this.allowlisted = false;
		this.allowlistReason = null;
		this.loaded = false;
		scope.orgId = '';
		soc.clearData();
	}

	private async verifyAllowlist(address: string): Promise<boolean> {
		this.allowlistChecking = true;
		try {
			const check = await checkAddressAllowlisted(address);
			this.allowlisted = check.allowed;
			this.allowlistReason = check.reason ?? null;
			this.allowlistChecked = true;
		} finally {
			this.allowlistChecking = false;
		}
		if (!this.allowlisted) {
			this.orgs = [];
			this.activeOrgId = '';
			scope.orgId = '';
			soc.clearData();
			this.loaded = true;
			return false;
		}
		return true;
	}

	private async syncOwnedOnChainOrgs(address: string) {
		try {
			const owned = await fetchOwnedOrgs(address);
			for (const o of owned) {
				await apiPost(soc.controlPlaneUrl, '/api/v1/orgs/register', {
					org_id: o.orgId,
					name: o.name,
					owner: address
				});
			}
		} catch {
			// Ignore Sui RPC errors (e.g. offline or local test wallets)
		}
	}

	private pickActiveOrg(): string {
		const saved = typeof localStorage !== 'undefined' ? localStorage.getItem(ACTIVE_KEY) : null;
		if (this.orgs.some((o) => o.org_id === this.activeOrgId)) return this.activeOrgId;
		return this.orgs.find((o) => o.org_id === saved)?.org_id ?? this.orgs[0]?.org_id ?? '';
	}

	private applySelectedOrg() {
		const keep = this.pickActiveOrg();
		if (keep !== this.activeOrgId || scope.orgId !== keep) {
			this.selectOrg(keep);
		} else if (keep) {
			soc.clearData();
			void soc.syncFromControlPlane();
		}
	}

	private needsOwnershipCheck(): boolean {
		return (
			STRICT_OWNERSHIP_GATE &&
			(!wallet.ownershipVerified || wallet.verifiedAddress !== wallet.address)
		);
	}

	async refresh(silent = false) {
		if (!wallet.connected || !wallet.address) {
			this.reset();
			return;
		}
		if (this.needsOwnershipCheck()) {
			this.clearUnverifiedState();
			return;
		}
		if (!silent) this.loading = true;
		scope.account = wallet.address;
		try {
			if (STRICT_OWNERSHIP_GATE && !(await this.verifyAllowlist(wallet.address))) {
				return;
			}
			if (!silent || !this.loaded) {
				await this.syncOwnedOnChainOrgs(wallet.address);
			}
			const mine = await apiGet<OrgSummary[]>(
				soc.controlPlaneUrl,
				`/api/v1/orgs/mine?account=${encodeURIComponent(wallet.address)}`
			);
			this.controlPlaneReachable = mine !== null;
			this.orgs = mine ?? [];
			this.applySelectedOrg();
			this.loaded = true;
		} finally {
			this.loading = false;
		}
	}
}

export const auth = new AuthStore();

