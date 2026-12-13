import { SuiJsonRpcClient, getJsonRpcFullnodeUrl } from '@mysten/sui/jsonRpc';
import { Transaction } from '@mysten/sui/transactions';
import { normalizeSuiAddress } from '@mysten/sui/utils';
import deployed from './deployed.json';

export const SUI_NETWORK = deployed.network as 'testnet' | 'devnet' | 'mainnet';
export const client = new SuiJsonRpcClient({ url: getJsonRpcFullnodeUrl(SUI_NETWORK), network: SUI_NETWORK });

export const THORIUM_PACKAGE_ID = deployed.packageId;
export const ACCESS_REGISTRY_ID = deployed.accessRegistryId ?? '';
export const ACCESS_ADMIN_CAP_ID = deployed.accessAdminCapId ?? '';
export const GLOBAL_REGISTRY_ID = deployed.globalRegistryId;
export const VERIFIER_CONFIG_ID = deployed.verifierConfigId;
export const SHARED_PROVER_POOL_ID = deployed.sharedProverPoolId;
export const XDR_CONFIG_ID = deployed.xdrConfigId;

export interface AccessRegistryState {
	admin: string;
	allowedAddresses: string[];
}

export async function fetchAccessRegistry(): Promise<AccessRegistryState | null> {
	if (!ACCESS_REGISTRY_ID) return null;
	try {
		const response = await client.getObject({
			id: ACCESS_REGISTRY_ID,
			options: { showContent: true }
		});
		if (response.data?.content?.dataType === 'moveObject') {
			const fields = response.data.content.fields as Record<string, unknown>;
			const allowedField = fields.allowed_addresses as
				| { fields?: { contents?: string[] } }
				| undefined;
			const admin = normalizeSuiAddress(String(fields.admin ?? ''));
			const allowedAddresses = (allowedField?.fields?.contents ?? []).map((a) =>
				normalizeSuiAddress(String(a))
			);
			return { admin, allowedAddresses };
		}
		return null;
	} catch (error) {
		console.error('Error fetching AccessRegistry:', error);
		return null;
	}
}

export async function checkAddressAllowlisted(
	address: string
): Promise<{ allowed: boolean; reason?: string }> {
	if (!address) {
		return { allowed: false, reason: 'No wallet address connected.' };
	}
	if (!ACCESS_REGISTRY_ID) {
		return {
			allowed: false,
			reason: 'AccessRegistry contract is not deployed on Sui testnet yet.'
		};
	}
	const reg = await fetchAccessRegistry();
	if (!reg) {
		return {
			allowed: false,
			reason: `Unable to load AccessRegistry (${ACCESS_REGISTRY_ID}) from Sui ${SUI_NETWORK}.`
		};
	}
	const normalized = normalizeSuiAddress(address);
	const allowed = normalized === reg.admin || reg.allowedAddresses.includes(normalized);
	if (!allowed) {
		return {
			allowed: false,
			reason: 'This wallet address is not in the on-chain AccessRegistry allowlist.'
		};
	}
	return { allowed: true };
}

export interface GlobalRegistryState {
	verifiedBinaryCount: number;
	nextRuleId: number;
}

export interface SharedProverPoolState {
	provers: string[];
}

export interface OwnedOrganization {
	orgId: string;
	capId: string;
	name: string;
	owner: string;
	devices: string[];
	provers: string[];
	inviteCount: number;
	useSharedProverPool: boolean;
}

interface CapPair {
	capId: string;
	orgId: string;
}

function extractCapPairs(
	items: Array<{ data?: { objectId?: string; content?: { dataType?: string; fields?: unknown } | null } | null }>
): CapPair[] {
	const pairs: CapPair[] = [];
	for (const item of items) {
		if (item.data?.content?.dataType !== 'moveObject') continue;
		const fields = item.data.content.fields as Record<string, unknown>;
		const orgId = String(fields.org_id ?? '');
		const capId = item.data.objectId ?? '';
		if (orgId && capId) pairs.push({ capId, orgId });
	}
	return pairs;
}

function parseOwnedOrg(
	pair: CapPair,
	obj: { data?: { content?: { dataType?: string; fields?: unknown } | null } | null } | undefined,
	fallbackOwner: string
): OwnedOrganization | null {
	if (obj?.data?.content?.dataType !== 'moveObject') return null;
	const f = obj.data.content.fields as Record<string, unknown>;
	const devField = f.devices as { fields?: { contents?: string[] } } | undefined;
	const provField = f.provers as { fields?: { contents?: string[] } } | undefined;
	return {
		orgId: pair.orgId,
		capId: pair.capId,
		name: String(f.name ?? 'Unnamed Org'),
		owner: String(f.owner ?? fallbackOwner),
		devices: devField?.fields?.contents ?? [],
		provers: provField?.fields?.contents ?? [],
		inviteCount: Number(f.invite_count ?? 0),
		useSharedProverPool: Boolean(f.use_shared_prover_pool ?? true)
	};
}

export async function fetchOwnedOrgs(ownerAddress: string): Promise<OwnedOrganization[]> {
	if (!ownerAddress) return [];
	try {
		const caps = await client.getOwnedObjects({
			owner: ownerAddress,
			filter: { StructType: `${THORIUM_PACKAGE_ID}::org::OrgAdminCap` },
			options: { showContent: true }
		});
		const capPairs = extractCapPairs(caps.data);
		if (capPairs.length === 0) return [];

		const orgObjs = await client.multiGetObjects({
			ids: capPairs.map((p) => p.orgId),
			options: { showContent: true }
		});
		return capPairs
			.map((pair, i) => parseOwnedOrg(pair, orgObjs[i], ownerAddress))
			.filter((o): o is OwnedOrganization => o !== null);
	} catch (error) {
		console.error('Error fetching owned organizations:', error);
		return [];
	}
}

export async function fetchGlobalRegistry(): Promise<GlobalRegistryState | null> {
	try {
		const response = await client.getObject({
			id: GLOBAL_REGISTRY_ID,
			options: { showContent: true }
		});

		if (response.data?.content?.dataType === 'moveObject') {
			const fields = response.data.content.fields as Record<string, unknown>;
			return {
				verifiedBinaryCount: Number(fields.verified_binary_count ?? 0),
				nextRuleId: Number(fields.next_rule_id ?? 1)
			};
		}
		return null;
	} catch (error) {
		console.error('Error fetching GlobalRegistry:', error);
		return null;
	}
}

export async function fetchSharedProverPool(): Promise<SharedProverPoolState | null> {
	try {
		const response = await client.getObject({
			id: SHARED_PROVER_POOL_ID,
			options: { showContent: true }
		});
		if (response.data?.content?.dataType === 'moveObject') {
			const fields = response.data.content.fields as Record<string, unknown>;
			const proversObj = fields.provers as { fields?: { contents?: string[] } } | undefined;
			return {
				provers: proversObj?.fields?.contents ?? []
			};
		}
		return null;
	} catch (error) {
		console.error('Error fetching SharedProverPool:', error);
		return null;
	}
}

export function buildCreateOrgTx(name: string): Transaction {
	const tx = new Transaction();
	tx.moveCall({
		target: `${THORIUM_PACKAGE_ID}::org::create_org`,
		arguments: [tx.object(ACCESS_REGISTRY_ID), tx.pure.string(name)]
	});
	return tx;
}

export function buildAddAllowedAddressTx(account: string): Transaction {
	const tx = new Transaction();
	tx.moveCall({
		target: `${THORIUM_PACKAGE_ID}::access::add_address`,
		arguments: [
			tx.object(ACCESS_REGISTRY_ID),
			tx.object(ACCESS_ADMIN_CAP_ID),
			tx.pure.address(account)
		]
	});
	return tx;
}

export function buildRemoveAllowedAddressTx(account: string): Transaction {
	const tx = new Transaction();
	tx.moveCall({
		target: `${THORIUM_PACKAGE_ID}::access::remove_address`,
		arguments: [
			tx.object(ACCESS_REGISTRY_ID),
			tx.object(ACCESS_ADMIN_CAP_ID),
			tx.pure.address(account)
		]
	});
	return tx;
}

export function buildCreateInviteTx(
	orgId: string,
		inviteHashBytes: Uint8Array,
	expiresEpoch = 0
): Transaction {
	const tx = new Transaction();
	tx.moveCall({
		target: `${THORIUM_PACKAGE_ID}::org::create_invite`,
		arguments: [
			tx.object(orgId),
			tx.pure.vector('u8', Array.from(inviteHashBytes)),
			tx.pure.u64(expiresEpoch)
		]
	});
	return tx;
}

export function buildCreateInvitesBulkTx(
	orgId: string,
		inviteHashes: Uint8Array[],
	expiresEpoch = 0
): Transaction {
	const tx = new Transaction();
	tx.moveCall({
		target: `${THORIUM_PACKAGE_ID}::org::create_invites_bulk`,
		arguments: [
			tx.object(orgId),
			tx.pure.vector(
				'vector<u8>',
				inviteHashes.map((h) => Array.from(h))
			),
			tx.pure.u64(expiresEpoch)
		]
	});
	return tx;
}

export function buildRevokeInviteTx(
	orgId: string,
		inviteHashBytes: Uint8Array
): Transaction {
	const tx = new Transaction();
	tx.moveCall({
		target: `${THORIUM_PACKAGE_ID}::org::revoke_invite`,
		arguments: [
			tx.object(orgId),
			tx.pure.vector('u8', Array.from(inviteHashBytes))
		]
	});
	return tx;
}

export function buildEnrollWithInviteTx(
	orgId: string,
	invitePreimageBytes: Uint8Array,
	deviceAddress: string
): Transaction {
	const tx = new Transaction();
	tx.moveCall({
		target: `${THORIUM_PACKAGE_ID}::org::enroll_with_invite`,
		arguments: [
			tx.object(orgId),
			tx.pure.vector('u8', Array.from(invitePreimageBytes)),
			tx.pure.address(deviceAddress)
		]
	});
	return tx;
}

export function buildEnrollBatchWithInvitesTx(
	orgId: string,
	items: Array<{ preimageBytes: Uint8Array; deviceAddress: string }>
): Transaction {
	const tx = new Transaction();
	for (const item of items) {
		tx.moveCall({
			target: `${THORIUM_PACKAGE_ID}::org::enroll_with_invite`,
			arguments: [
				tx.object(orgId),
				tx.pure.vector('u8', Array.from(item.preimageBytes)),
				tx.pure.address(item.deviceAddress)
			]
		});
	}
	return tx;
}

export function buildRevokeDeviceTx(orgId: string, deviceAddress: string): Transaction {
	const tx = new Transaction();
	tx.moveCall({
		target: `${THORIUM_PACKAGE_ID}::org::revoke_device`,
		arguments: [tx.object(orgId), tx.pure.address(deviceAddress)]
	});
	return tx;
}

export function buildAssignProverTx(orgId: string, proverAddress: string): Transaction {
	const tx = new Transaction();
	tx.moveCall({
		target: `${THORIUM_PACKAGE_ID}::org::assign_prover`,
		arguments: [tx.object(orgId), tx.pure.address(proverAddress)]
	});
	return tx;
}

export function buildCreateListTx(
	orgId: string,
		name: string,
	isPublic: boolean
): Transaction {
	const tx = new Transaction();
	tx.moveCall({
		target: `${THORIUM_PACKAGE_ID}::org::create_list`,
		arguments: [tx.object(orgId), tx.pure.string(name), tx.pure.bool(isPublic)]
	});
	return tx;
}

export function buildPublishBlockingRuleTx(
	patternId: number,
	name: string,
	targetHashHex: string
): Transaction {
	const tx = new Transaction();
	const cleanHex = targetHashHex.replace(/^0x/, '');
	const bytes: number[] = [];
	for (let i = 0; i < cleanHex.length; i += 2) {
		bytes.push(parseInt(cleanHex.slice(i, i + 2), 16));
	}
	tx.moveCall({
		target: `${THORIUM_PACKAGE_ID}::registry::publish_blocking_rule`,
		arguments: [
			tx.object(ACCESS_REGISTRY_ID),
			tx.object(GLOBAL_REGISTRY_ID),
			tx.pure.u32(patternId),
			tx.pure.string(name),
			tx.pure.vector('u8', bytes)
		]
	});
	return tx;
}
