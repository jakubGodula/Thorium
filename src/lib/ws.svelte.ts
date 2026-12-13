import { scoped } from '$lib/scope';

export interface LiveTelemetryEvent {
	agent_id: string;
	hostname?: string;
	timestamp: string;
	event_type: string;
	category?: string;
	severity?: string;
	ebpf_active: boolean;
	data: unknown;
	signature: string;
}

export type WsStatus = 'disconnected' | 'connecting' | 'connected' | 'error';

class AgentWebSocketClient {
	status = $state<WsStatus>('disconnected');
	endpoint = $state('ws://127.0.0.1:8080/api/v1/ws/telemetry');
	selectedHost = $state<string>('');
	events = $state<LiveTelemetryEvent[]>([]);
	paused = $state(false);
	lastError = $state<string | null>(null);
	private socket: WebSocket | null = null;
	private manualClose = false;
	private reconnectTimer: ReturnType<typeof setTimeout> | null = null;

	connectForHost(baseHttpUrl: string, hostname: string) {
		this.selectedHost = hostname;
		const wsBase = baseHttpUrl.replace(/^http/i, 'ws').replace(/\/+$/, '');
		const rawUrl = hostname
			? `${wsBase}/api/v1/ws/telemetry?host=${encodeURIComponent(hostname)}`
			: `${wsBase}/api/v1/ws/telemetry`;
		this.events = [];
		this.connect(scoped(rawUrl));
	}

	connect(url?: string) {
		if (url) this.endpoint = url;
		this.manualClose = false;
		if (this.reconnectTimer) {
			clearTimeout(this.reconnectTimer);
			this.reconnectTimer = null;
		}
		this.closeSocket();
		if (typeof WebSocket === 'undefined') return;

		this.status = 'connecting';
		this.lastError = null;
		try {
			const ws = new WebSocket(this.endpoint);
			this.socket = ws;

			ws.onopen = () => {
				this.status = 'connected';
				this.lastError = null;
			};
			ws.onmessage = (ev) => {
				if (this.paused) return;
				try {
					const parsed = JSON.parse(String(ev.data)) as LiveTelemetryEvent;
					this.events = [parsed, ...this.events].slice(0, 200);
				} catch {
					// Ignore non-JSON frames
				}
			};
			ws.onerror = () => {
				this.status = 'error';
				this.lastError = `Unable to reach stream at ${this.endpoint}`;
			};
			ws.onclose = () => {
				this.socket = null;
				if (!this.manualClose) {
					this.status = 'disconnected';
					this.reconnectTimer = setTimeout(() => {
						if (!this.manualClose) this.connect();
					}, 3000);
				} else {
					this.status = 'disconnected';
				}
			};
		} catch (err) {
			this.status = 'error';
			this.lastError = String(err);
		}
	}

	private closeSocket() {
		if (this.socket) {
			this.socket.close();
			this.socket = null;
		}
	}

	disconnect() {
		this.manualClose = true;
		if (this.reconnectTimer) {
			clearTimeout(this.reconnectTimer);
			this.reconnectTimer = null;
		}
		this.closeSocket();
		this.status = 'disconnected';
	}

	clear() {
		this.events = [];
	}
}

export const agentWs = new AgentWebSocketClient();
