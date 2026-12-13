/**
 * Active organization + wallet account scope. Every control-plane request carries
 * `org_id` and `account` so that thorium-control enforces per-org multi-tenancy and
 * Group Policy (full vs. anonymized visibility) server-side.
 */
export const scope = { orgId: '', account: '' };

export function scoped(url: string): string {
	if (!scope.orgId) return url;
	const sep = url.includes('?') ? '&' : '?';
	return `${url}${sep}org_id=${encodeURIComponent(scope.orgId)}&account=${encodeURIComponent(scope.account)}`;
}

export function scopedFetch(input: string, init?: RequestInit): Promise<Response> {
	return fetch(scoped(input), init);
}

