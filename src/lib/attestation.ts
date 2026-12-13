export interface DecodedAttestation {
	valid: boolean;
	byteLength: number;
	binarySha256: string;
	behaviorPatternId: number;
	evidenceCommitment: string;
	nullifier: string;
	capabilityBitmask: number;
	capabilities: string[];
	epochDay: number;
	epochDateUtc: string;
}

const CAPABILITY_FLAGS: Array<[number, string]> = [
	[1 << 0, 'EXEC_UNSIGNED'],
	[1 << 1, 'NET_EGRESS'],
	[1 << 2, 'PTRACE_INJECT'],
	[1 << 3, 'KMOD_LOAD'],
	[1 << 4, 'SENSITIVE_FILE'],
	[1 << 5, 'PRIV_ESC']
];

function readU32BE(bytes: Uint8Array, offset: number): number {
	return (
		((bytes[offset] << 24) |
			(bytes[offset + 1] << 16) |
			(bytes[offset + 2] << 8) |
			bytes[offset + 3]) >>>
		0
	);
}

function toHex(bytes: Uint8Array): string {
	return Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
}

export function decodePublicAttestation(rawHex: string): DecodedAttestation {
	const clean = rawHex.trim().replace(/^0x/i, '').replace(/\s+/g, '');
	const byteLength = Math.floor(clean.length / 2);
	if (clean.length < 216 || !/^[0-9a-fA-F]+$/.test(clean)) {
		return {
			valid: false,
			byteLength,
			binarySha256: '',
			behaviorPatternId: 0,
			evidenceCommitment: '',
			nullifier: '',
			capabilityBitmask: 0,
			capabilities: [],
			epochDay: 0,
			epochDateUtc: '—'
		};
	}

	const bytes = new Uint8Array(108);
	for (let i = 0; i < 108; i++) {
		bytes[i] = parseInt(clean.slice(i * 2, i * 2 + 2), 16);
	}

	const binarySha256 = toHex(bytes.slice(0, 32));
	const behaviorPatternId = readU32BE(bytes, 32);
	const evidenceCommitment = toHex(bytes.slice(36, 68));
	const nullifier = toHex(bytes.slice(68, 100));
	const capabilityBitmask = readU32BE(bytes, 100);
	const epochDay = readU32BE(bytes, 104);

	const capabilities = CAPABILITY_FLAGS.filter(([bit]) => (capabilityBitmask & bit) !== 0).map(
		([, label]) => label
	);

	const epochDateUtc =
		epochDay > 0 ? new Date(epochDay * 86400 * 1000).toISOString().slice(0, 10) : 'epoch-0';

	return {
		valid: true,
		byteLength,
		binarySha256,
		behaviorPatternId,
		evidenceCommitment,
		nullifier,
		capabilityBitmask,
		capabilities,
		epochDay,
		epochDateUtc
	};
}

