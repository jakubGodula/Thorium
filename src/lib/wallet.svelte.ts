import type { Transaction } from '@mysten/sui/transactions';
import { verifyPersonalMessageSignature } from '@mysten/sui/verify';
import {
	registerSlushWallet,
	SLUSH_WALLET_ICON,
	SLUSH_WALLET_NAME
} from '@mysten/slush-wallet';
import {
	getWallets,
	isWalletWithRequiredFeatureSet,
	signAndExecuteTransaction as standardSignAndExecute,
	type SuiChain,
	type SuiSignPersonalMessageFeature,
	type SuiWalletFeatures,
	type Wallet,
	type WalletAccount,
	type WalletWithFeatures
} from '@mysten/wallet-standard';
import { SUI_NETWORK, client } from '$lib/sui';
import { toast } from '$lib/toast.svelte';

const TARGET_CHAIN: SuiChain = `sui:${SUI_NETWORK}`;
export const STRICT_OWNERSHIP_GATE = SUI_NETWORK === 'testnet' || SUI_NETWORK === 'mainnet';
const STORAGE_KEY = 'thorium_last_wallet';
const ACTIVE_ADDR_KEY = 'thorium_active_address';
const LOCAL_WALLETS_KEY = 'thorium_local_wallets';

export interface LocalTestWallet {
	address: string;
	label: string;
}

export interface WalletEntry {
	address: string;
	label: string;
	source: 'wallet' | 'local';
	walletName?: string;
}

function sortSlushFirst(list: readonly Wallet[]): Wallet[] {
	return [...list].sort((a, b) => {
		const aSlush = a.name.toLowerCase().includes('slush') ? 0 : 1;
		const bSlush = b.name.toLowerCase().includes('slush') ? 0 : 1;
		return aSlush - bSlush;
	});
}

function generateSuiAddress(): string {
	const bytes = new Uint8Array(32);
	crypto.getRandomValues(bytes);
	return '0x' + Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
}

function loadLocalWallets(): LocalTestWallet[] {
	if (typeof window === 'undefined') return [];
	try {
		const raw = localStorage.getItem(LOCAL_WALLETS_KEY);
		if (!raw) return [];
		const parsed = JSON.parse(raw);
		if (!Array.isArray(parsed)) return [];
		return parsed.filter(
			(w): w is LocalTestWallet =>
				Boolean(w && typeof w.address === 'string' && typeof w.label === 'string')
		);
	} catch {
		return [];
	}
}

function saveLocalWallets(list: LocalTestWallet[]) {
	if (typeof window === 'undefined') return;
	localStorage.setItem(LOCAL_WALLETS_KEY, JSON.stringify(list));
}

class SuiWalletStore {
	wallets = $state<Wallet[]>([]);
	activeWallet = $state<Wallet | null>(null);
	localWallets = $state<LocalTestWallet[]>([]);
	address = $state<string>('');
	connected = $state(false);
	connecting = $state(false);
	verifying = $state(false);
	ownershipVerified = $state(false);
	verifiedAddress = $state('');
	isLocal = $state(false);
	lastError = $state<string | null>(null);
	readonly slushIcon = SLUSH_WALLET_ICON;
	private initialized = false;

	shortAddress = $derived(
		this.address ? `${this.address.slice(0, 6)}...${this.address.slice(-4)}` : ''
	);

	activeLabel = $derived.by(() => {
		if (!this.address) return '';
		const local = this.localWallets.find((w) => w.address === this.address);
		if (local) return local.label;
		return this.activeWallet?.name ?? 'Sui Wallet';
	});

	allAccounts = $derived.by<WalletEntry[]>(() => {
		const out: WalletEntry[] = [];
		const seen = new Set<string>();
		for (const w of this.wallets) {
			for (const acc of w.accounts) {
				if (!acc.address || seen.has(acc.address)) continue;
				seen.add(acc.address);
				out.push({
					address: acc.address,
					label: acc.label || w.name,
					source: 'wallet',
					walletName: w.name
				});
			}
		}
		for (const lw of this.localWallets) {
			if (STRICT_OWNERSHIP_GATE) break;
			if (seen.has(lw.address)) continue;
			seen.add(lw.address);
			out.push({
				address: lw.address,
				label: lw.label,
				source: 'local'
			});
		}
		return out;
	});

	hasSlush = $derived(this.wallets.some((w) => w.name.toLowerCase().includes('slush')));

	init() {
		if (this.initialized || typeof window === 'undefined') return;
		this.initialized = true;
		this.localWallets = loadLocalWallets();

		// Register official Slush web wallet adapter alongside any Slush browser extension
		try {
			registerSlushWallet('Thorium');
		} catch {
			// Ignore duplicate registration in HMR
		}

		const registry = getWallets();
		const syncWallets = () => {
			const suiWallets = registry.get().filter((w) => isWalletWithRequiredFeatureSet(w));
			this.wallets = sortSlushFirst(suiWallets);

			if (!this.connected) {
				const savedMode = localStorage.getItem(STORAGE_KEY);
				const savedAddr = localStorage.getItem(ACTIVE_ADDR_KEY);

				if (!STRICT_OWNERSHIP_GATE && savedMode === '__local__' && savedAddr) {
					const local = this.localWallets.find((w) => w.address === savedAddr);
					if (local) {
						this.activeWallet = null;
						this.address = local.address;
						this.isLocal = true;
						this.ownershipVerified = false;
						this.verifiedAddress = '';
						this.connected = true;
						return;
					}
				}

				if (savedMode && savedMode !== '__local__') {
					const match = this.wallets.find((w) => w.name === savedMode && w.accounts.length > 0);
					const acc =
						match?.accounts.find((a) => a.address === savedAddr) ?? match?.accounts[0];
					if (match && acc?.address) {
						this.activeWallet = match;
						this.address = acc.address;
						this.isLocal = false;
						this.connected = true;
					}
				}
			}
		};

		syncWallets();
		registry.on('register', syncWallets);
		registry.on('unregister', syncWallets);
	}

	async connectSlush(): Promise<boolean> {
		this.init();
		const slushExt = this.wallets.find(
			(w) => w.name.toLowerCase().includes('slush') && !w.id?.includes('web')
		);
		const slushAny =
			slushExt ?? this.wallets.find((w) => w.name.toLowerCase().includes('slush'));
		return this.connect(slushAny?.name ?? SLUSH_WALLET_NAME);
	}

	private resolveWallet(preferredName?: string): Wallet | undefined {
		if (!preferredName) return this.wallets[0];
		return (
			this.wallets.find((w) => w.name === preferredName) ??
			this.wallets.find((w) => w.name.toLowerCase().includes(preferredName.toLowerCase())) ??
			this.wallets[0]
		);
	}

	private subscribeWalletEvents(chosen: Wallet) {
		const eventsFeat = chosen.features['standard:events'] as
			| {
					on: (
						event: 'change',
						cb: (props: { accounts?: readonly WalletAccount[] }) => void
					) => () => void;
			  }
			| undefined;
		eventsFeat?.on('change', ({ accounts }) => {
			if (this.isLocal || !accounts) return;
			if (accounts.length === 0) {
				this.activeWallet = null;
				this.address = '';
				this.ownershipVerified = false;
				this.verifiedAddress = '';
				this.connected = false;
				localStorage.removeItem(STORAGE_KEY);
				localStorage.removeItem(ACTIVE_ADDR_KEY);
				return;
			}
			const nextAddr = accounts[0]?.address;
			if (!nextAddr) return;
			if (nextAddr !== this.address) {
				this.ownershipVerified = false;
				this.verifiedAddress = '';
			}
			this.address = nextAddr;
			localStorage.setItem(ACTIVE_ADDR_KEY, nextAddr);
		});
	}

	async connect(preferredName?: string): Promise<boolean> {
		this.init();
		this.connecting = true;
		this.lastError = null;
		try {
			if (this.wallets.length === 0) {
				await new Promise((r) => setTimeout(r, 150));
			}

			const chosen = this.resolveWallet(preferredName);
			if (!chosen) {
				throw new Error('Slush Wallet is still initializing; please try again.');
			}

			const connectFeat = chosen.features['standard:connect'] as
				| { connect: () => Promise<{ accounts: readonly WalletAccount[] }> }
				| undefined;
			if (!connectFeat?.connect) {
				throw new Error(`${chosen.name} does not support standard:connect`);
			}

			const res = await connectFeat.connect();
			const acct = res.accounts?.[0] ?? chosen.accounts?.[0];
			if (!acct?.address) {
				throw new Error(`No Sui account authorized in ${chosen.name}`);
			}

			this.activeWallet = chosen;
			this.address = acct.address;
			this.isLocal = false;
			this.ownershipVerified = false;
			this.verifiedAddress = '';
			this.connected = true;
			localStorage.setItem(STORAGE_KEY, chosen.name);
			localStorage.setItem(ACTIVE_ADDR_KEY, acct.address);

			this.subscribeWalletEvents(chosen);

			if (STRICT_OWNERSHIP_GATE) {
				await this.verifyOwnership();
			} else {
				toast.push(`Signed in with ${chosen.name} (${this.shortAddress})`, 'success');
			}
			return true;
		} catch (err) {
			this.lastError = err instanceof Error ? err.message : String(err);
			toast.push(`Slush sign-in failed: ${this.lastError}`, 'error');
			return false;
		} finally {
			this.connecting = false;
		}
	}

	async verifyOwnership(): Promise<boolean> {
		if (!this.connected || !this.address || !this.activeWallet || this.isLocal) {
			this.ownershipVerified = false;
			this.verifiedAddress = '';
			return false;
		}
		this.verifying = true;
		this.lastError = null;
		try {
			const account =
				this.activeWallet.accounts.find((a) => a.address === this.address) ??
				this.activeWallet.accounts[0];
			if (!account) {
				throw new Error('Selected account not found in connected wallet.');
			}

			const signFeature = this.activeWallet.features['sui:signPersonalMessage'] as
				| SuiSignPersonalMessageFeature['sui:signPersonalMessage']
				| undefined;
			if (!signFeature?.signPersonalMessage) {
				throw new Error(
					`${this.activeWallet.name} does not support sui:signPersonalMessage ownership verification.`
				);
			}

			const nonceBytes = new Uint8Array(16);
			crypto.getRandomValues(nonceBytes);
			const nonce = Array.from(nonceBytes, (b) => b.toString(16).padStart(2, '0')).join('');
			const challenge = [
				`Thorium Access Verification`,
				`Network: ${SUI_NETWORK}`,
				`Address: ${account.address}`,
				`Nonce: ${nonce}`,
				`IssuedAt: ${new Date().toISOString()}`
			].join('\n');
			const messageBytes = new TextEncoder().encode(challenge);

			const signed = await signFeature.signPersonalMessage({
				message: messageBytes,
				account
			});

			await verifyPersonalMessageSignature(messageBytes, signed.signature, {
				client,
				address: account.address
			});

			this.ownershipVerified = true;
			this.verifiedAddress = account.address;
			toast.push(`Verified wallet ownership (${this.shortAddress})`, 'success');
			return true;
		} catch (err) {
			this.ownershipVerified = false;
			this.verifiedAddress = '';
			this.lastError = err instanceof Error ? err.message : String(err);
			toast.push(`Ownership verification failed: ${this.lastError}`, 'error');
			return false;
		} finally {
			this.verifying = false;
		}
	}

	addLocalWallet(label: string, customAddress?: string, switchNow = true): LocalTestWallet {
		if (STRICT_OWNERSHIP_GATE) {
			toast.push(
				`Local test wallets are disabled on Sui ${SUI_NETWORK}; connect a real Sui wallet.`,
				'error'
			);
			return { address: '', label: '' };
		}
		this.init();
		const cleanLabel = label.trim() || `Test Wallet ${this.localWallets.length + 1}`;
		const rawAddr = (customAddress ?? '').trim();
		const address = rawAddr
			? rawAddr.startsWith('0x')
				? rawAddr.toLowerCase()
				: `0x${rawAddr.toLowerCase()}`
			: generateSuiAddress();

		const existing = this.localWallets.find((w) => w.address === address);
		const entry: LocalTestWallet = existing ?? { address, label: cleanLabel };
		if (!existing) {
			this.localWallets = [...this.localWallets, entry];
			saveLocalWallets(this.localWallets);
		}
		if (switchNow) {
			this.selectAccount(entry.address);
		}
		return entry;
	}

	removeLocalWallet(address: string) {
		this.localWallets = this.localWallets.filter((w) => w.address !== address);
		saveLocalWallets(this.localWallets);
		if (this.isLocal && this.address === address) {
			const fallback = this.allAccounts[0];
			if (fallback) {
				this.selectAccount(fallback.address);
			} else {
				void this.disconnect();
			}
		}
	}

	selectAccount(address: string) {
		this.init();
		for (const w of this.wallets) {
			const acc = w.accounts.find((a) => a.address === address);
			if (acc) {
				const changed = acc.address !== this.address;
				this.activeWallet = w;
				this.address = acc.address;
				this.isLocal = false;
				if (changed) {
					this.ownershipVerified = false;
					this.verifiedAddress = '';
				}
				this.connected = true;
				localStorage.setItem(STORAGE_KEY, w.name);
				localStorage.setItem(ACTIVE_ADDR_KEY, acc.address);
				toast.push(`Switched to ${acc.label || w.name} (${this.shortAddress})`, 'info');
				if (STRICT_OWNERSHIP_GATE && !this.ownershipVerified) {
					void this.verifyOwnership();
				}
				return;
			}
		}
		if (STRICT_OWNERSHIP_GATE) return;
		const local = this.localWallets.find((w) => w.address === address);
		if (local) {
			this.activeWallet = null;
			this.address = local.address;
			this.isLocal = true;
			this.connected = true;
			localStorage.setItem(STORAGE_KEY, '__local__');
			localStorage.setItem(ACTIVE_ADDR_KEY, local.address);
			toast.push(`Switched to ${local.label} (${this.shortAddress})`, 'info');
		}
	}

	async disconnect() {
		try {
			const disc = this.activeWallet?.features['standard:disconnect'] as
				| { disconnect: () => Promise<void> }
				| undefined;
			if (disc?.disconnect) await disc.disconnect();
		} catch {
			// Ignore disconnect errors
		}
		localStorage.removeItem(STORAGE_KEY);
		localStorage.removeItem(ACTIVE_ADDR_KEY);
		this.activeWallet = null;
		this.address = '';
		this.ownershipVerified = false;
		this.verifiedAddress = '';
		this.isLocal = false;
		this.connected = false;
	}

	async signAndExecuteTransaction(tx: Transaction) {
		if (this.isLocal) {
			throw new Error(
				'Local test wallet cannot sign on-chain Sui transactions — switch to Slush or use Control-Plane mode'
			);
		}
		if (!this.connected || !this.address) {
			const ok = await this.connectSlush();
			if (!ok) throw new Error('Sign in with Slush wallet first');
		}
		if (!this.activeWallet) {
			throw new Error('No active Slush wallet session');
		}

		const account =
			this.activeWallet.accounts.find((a) => a.address === this.address) ??
			this.activeWallet.accounts[0];
		if (!account) {
			throw new Error('Selected account not found in Slush wallet');
		}

		const res = await standardSignAndExecute(
			this.activeWallet as WalletWithFeatures<Partial<SuiWalletFeatures>>,
			{
				transaction: {
					toJSON: () => tx.toJSON({ client })
				},
				account,
				chain: TARGET_CHAIN
			}
		);

		return client.waitForTransaction({
			digest: res.digest,
			options: { showEffects: true, showObjectChanges: true }
		});
	}
}

export const wallet = new SuiWalletStore();
