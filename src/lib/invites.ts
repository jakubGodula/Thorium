export interface InviteItem {
	token: string;
	invite_hash_hex: string;
	commitment: Uint8Array;
}

export function bytesToHex(bytes: Uint8Array): string {
	return Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
}

export async function sha256Bytes(input: Uint8Array): Promise<Uint8Array> {
	const buf = await crypto.subtle.digest('SHA-256', input as BufferSource);
	return new Uint8Array(buf);
}

/** Generates `count` unique random single-use codes with their SHA-256 commitments. */
export async function generateInviteBatch(count: number, prefix = 'thor_inv_'): Promise<InviteItem[]> {
	const seen = new Set<string>();
	const items: InviteItem[] = [];
	while (items.length < count) {
		const token = `${prefix}${bytesToHex(crypto.getRandomValues(new Uint8Array(16)))}`;
		if (seen.has(token)) continue;
		seen.add(token);
		const commitment = await sha256Bytes(new TextEncoder().encode(token));
		items.push({ token, invite_hash_hex: bytesToHex(commitment), commitment });
	}
	return items;
}

