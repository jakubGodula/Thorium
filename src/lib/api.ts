import { scopedFetch } from '$lib/scope';

export interface ApiSoftwareRow {
	name: string;
	version: string;
	manager: string;
	hosts: number;
	cve_id?: string;
	cve_severity?: string;
}

export interface ApiComplianceRow {
	control: string;
	framework: string;
	passing: number;
	total: number;
}

export interface ApiDetectorRule {
	id: string;
	name: string;
	description: string;
	mitre: string;
	engine: string;
	severity: string;
	enabled: boolean;
}

export interface ApiEndpointDetail {
	hostname: string;
	agent_id: string;
	os: string;
	distro: string;
	kernel: string;
	arch: string;
	ip: string;
	cpu_count: number;
	memory_mb: number;
	disk_total_gb: number;
	disk_free_gb: number;
	engine: string;
	ebpf_active: boolean;
	isolated: boolean;
	agent_version: string;
	prover_mode: string;
	packages: Array<{ name: string; version: string; manager: string }>;
	listening_ports: Array<{ protocol: string; local_addr: string; port: number }>;
	posture_checks: Array<{ id: string; name: string; framework: string; passed: boolean; detail: string }>;
	timestamp_unix: number;
}

export async function apiGet<T>(baseUrl: string, path: string): Promise<T | null> {
	try {
		const res = await scopedFetch(`${baseUrl}${path}`);
		if (!res.ok) return null;
		return (await res.json()) as T;
	} catch {
		return null;
	}
}

export async function apiPost<T>(baseUrl: string, path: string, body?: unknown): Promise<T | null> {
	try {
		const res = await scopedFetch(`${baseUrl}${path}`, {
			method: 'POST',
			headers: { 'Content-Type': 'application/json' },
			body: body !== undefined ? JSON.stringify(body) : undefined
		});
		if (!res.ok) return null;
		return (await res.json()) as T;
	} catch {
		return null;
	}
}

