import { scopedFetch, scope } from '$lib/scope';
export type Severity = 'Critical' | 'High' | 'Medium' | 'Low';
export type AlertStatus = 'Open' | 'Investigating' | 'Resolved';

export interface SocAlert {
	id: string;
	ruleId?: string;
	timestamp: string;
	title: string;
	mitre: string;
	hostname: string;
	sourceIp: string;
	binarySha256: string;
	binaryPath?: string;
	pid?: number;
	severity: Severity;
	action: 'Blocked (-EPERM)' | 'Isolated' | 'Alerted';
	zkStatus: 'Verified on Sui' | 'Proving' | 'Pending';
	status: AlertStatus;
}

export interface EndpointHost {
	hostname: string;
	agentId: string;
	suiAddress: string;
	ip: string;
	os: string;
	kernel: string;
	engine: string;
	ebpfActive: boolean;
	proverMode: string;
	isolated: boolean;
	status: 'Online' | 'Offline';
	lastSeen: string;
}

export interface SiemLog {
	id: string;
	timestamp: string;
	hostname: string;
	category: 'Process' | 'Network' | 'Auth' | 'eBPF Block';
	event: string;
	detail: string;
	ip: string;
	risk: Severity;
}

export interface ZkProofItem {
	id: string;
	timestamp: string;
	hostname: string;
	proverEndpoint: string;
	binarySha256Hex: string;
	behaviorPatternId: number;
	curveId: number;
	status: string;
	verifyingKeyHex: string;
	publicInputsHex: string;
	proofPointsHex: string;
}

class SocStore {
	searchQuery = $state('');
	timeRange = $state<'15m' | '1h' | '24h' | '7d'>('24h');

	alerts = $state<SocAlert[]>([]);

	endpoints = $state<EndpointHost[]>([]);

	siemLogs = $state<SiemLog[]>([]);

	controlPlaneUrl = $state('http://127.0.0.1:8080');
	controlPlaneOnline = $state(false);

	zkProofs = $state<ZkProofItem[]>([]);

	clearData() {
		this.alerts = [];
		this.endpoints = [];
		this.siemLogs = [];
		this.zkProofs = [];
	}

	async syncFromControlPlane() {
		if (!scope.orgId) {
			this.clearData();
			return;
		}
		try {
			const healthRes = await scopedFetch(`${this.controlPlaneUrl}/api/v1/health`);
			if (!healthRes.ok) {
				this.controlPlaneOnline = false;
				return;
			}
			this.controlPlaneOnline = true;

			const [alertsRes, endpointsRes, eventsRes, zkRes] = await Promise.all([
				scopedFetch(`${this.controlPlaneUrl}/api/v1/alerts`),
				scopedFetch(`${this.controlPlaneUrl}/api/v1/inventory/endpoints`),
				scopedFetch(`${this.controlPlaneUrl}/api/v1/siem/events`),
				scopedFetch(`${this.controlPlaneUrl}/api/v1/zkproofs`)
			]);

			if (!alertsRes.ok) this.alerts = [];
			if (!endpointsRes.ok) this.endpoints = [];
			if (!eventsRes.ok) this.siemLogs = [];
			if (!zkRes.ok) this.zkProofs = [];

			if (alertsRes.ok) {
				const remoteAlerts = (await alertsRes.json()) as Array<{
					id: string;
					rule_id?: string;
					timestamp_unix: number;
					title: string;
					mitre: string;
					hostname: string;
					source_ip: string;
					binary_sha256: string;
					binary_path?: string;
					pid?: number;
					severity: string;
					action: string;
					zk_status: string;
					status: string;
				}>;
				{
					this.alerts = remoteAlerts.map((a) => ({
						id: a.id,
						ruleId: a.rule_id,
						timestamp: new Date(a.timestamp_unix * 1000).toISOString().replace('T', ' ').slice(0, 19),
						title: a.title,
						mitre: a.mitre,
						hostname: a.hostname,
						sourceIp: a.source_ip,
						binarySha256: a.binary_sha256 || '0x0000...0000',
						binaryPath: a.binary_path,
						pid: a.pid,
						severity: (a.severity.charAt(0).toUpperCase() + a.severity.slice(1)) as Severity,
						action: a.action as SocAlert['action'],
						zkStatus: a.zk_status as SocAlert['zkStatus'],
						status: (a.status.charAt(0).toUpperCase() + a.status.slice(1)) as AlertStatus
					}));
				}
			}

			if (endpointsRes.ok) {
				const remoteEps = (await endpointsRes.json()) as Array<{
					hostname: string;
					agent_id: string;
					ip: string;
					distro: string;
					kernel: string;
					engine: string;
					ebpf_active: boolean;
					prover_mode: string;
					isolated: boolean;
					timestamp_unix: number;
				}>;
				{
					this.endpoints = remoteEps.map((ep) => ({
						hostname: ep.hostname,
						agentId: ep.agent_id,
						suiAddress: '0x0000...0000',
						ip: ep.ip,
						os: ep.distro,
						kernel: ep.kernel,
						engine: ep.engine,
						ebpfActive: ep.ebpf_active,
						proverMode: ep.prover_mode,
						isolated: ep.isolated,
						status: 'Online',
						lastSeen: `${Math.max(1, Math.floor(Date.now() / 1000 - ep.timestamp_unix))}s ago`
					}));
				}
			}

			if (eventsRes.ok) {
				const remoteEvs = (await eventsRes.json()) as Array<{
					id: string;
					timestamp_unix: number;
					hostname: string;
					category: string;
					severity: string;
					action: string;
					summary: string;
				}>;
				{
					this.siemLogs = remoteEvs
						.slice(-100)
						.reverse()
						.map((e) => ({
						id: e.id,
						timestamp: new Date(e.timestamp_unix * 1000).toISOString().replace('T', ' ').slice(0, 19),
						hostname: e.hostname,
						category:
							e.category === 'ebpf_block'
								? 'eBPF Block'
								: ((e.category.charAt(0).toUpperCase() + e.category.slice(1)) as SiemLog['category']),
						event: e.action.toUpperCase(),
						detail: e.summary,
						ip: '0.0.0.0',
						risk: (e.severity.charAt(0).toUpperCase() + e.severity.slice(1)) as Severity
					}));
				}
			}

			if (zkRes.ok) {
				const remoteZk = (await zkRes.json()) as Array<{
					id: string;
					timestamp_unix: number;
					hostname: string;
					prover_endpoint: string;
					binary_sha256_hex: string;
					behavior_pattern_id: number;
					curve_id: number;
					status: string;
					verifying_key_hex: string;
					public_inputs_hex: string;
					proof_points_hex: string;
				}>;
				{
					this.zkProofs = remoteZk.map((z) => ({
						id: z.id,
						timestamp: new Date(z.timestamp_unix * 1000).toISOString().replace('T', ' ').slice(0, 19),
						hostname: z.hostname,
						proverEndpoint: z.prover_endpoint,
						binarySha256Hex: z.binary_sha256_hex,
						behaviorPatternId: z.behavior_pattern_id,
						curveId: z.curve_id,
						status: z.status,
						verifyingKeyHex: z.verifying_key_hex,
						publicInputsHex: z.public_inputs_hex,
						proofPointsHex: z.proof_points_hex
					}));
				}
			}
		} catch {
			this.controlPlaneOnline = false;
		}
	}

	setAlertStatus(id: string, status: AlertStatus) {
		this.alerts = this.alerts.map((a) => (a.id === id ? { ...a, status } : a));
		if (this.controlPlaneOnline) {
			void scopedFetch(`${this.controlPlaneUrl}/api/v1/alerts/${encodeURIComponent(id)}/status`, {
				method: 'POST',
				headers: { 'Content-Type': 'application/json' },
				body: JSON.stringify({ status: status.toLowerCase() })
			}).catch(() => {});
		}
	}

	toggleIsolation(hostname: string) {
		let nextIsolated = false;
		this.endpoints = this.endpoints.map((ep) => {
			if (ep.hostname === hostname) {
				nextIsolated = !ep.isolated;
				return { ...ep, isolated: nextIsolated };
			}
			return ep;
		});
		if (this.controlPlaneOnline) {
			void scopedFetch(`${this.controlPlaneUrl}/api/v1/endpoints/${encodeURIComponent(hostname)}/command`, {
				method: 'POST',
				headers: { 'Content-Type': 'application/json' },
				body: JSON.stringify({
					type: 'isolate_host',
					command_id: `CMD-${Date.now()}`,
					isolate: nextIsolated
				})
			}).catch(() => {});
		}
	}

	sendEndpointCommand(hostname: string, cmd: Record<string, unknown>) {
		if (!this.controlPlaneOnline) return;
		void scopedFetch(`${this.controlPlaneUrl}/api/v1/endpoints/${encodeURIComponent(hostname)}/command`, {
			method: 'POST',
			headers: { 'Content-Type': 'application/json' },
			body: JSON.stringify({ command_id: `CMD-${Date.now()}`, ...cmd })
		}).catch(() => {});
	}

	revokeEndpoint(hostname: string) {
		this.endpoints = this.endpoints.map((ep) =>
			ep.hostname === hostname ? { ...ep, status: 'Offline' } : ep
		);
	}
}

export const soc = new SocStore();

