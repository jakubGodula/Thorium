<script lang="ts">
	let { value }: { value: string } = $props();

	let tone = $derived.by(() => {
		const v = value.toLowerCase();
		if (['critical', 'isolated', 'failed', 'offline', 'revoked', 'blocked (-eperm)', 'exec_blocked'].includes(v)) {
			return 'danger';
		}
		if (['high', 'investigating', 'proving'].includes(v)) {
			return 'high';
		}
		if (['medium', 'pending', 'paused'].includes(v)) {
			return 'warning';
		}
		if (['online', 'resolved', 'verified on sui', 'active', 'enabled', 'passing', 'clean', 'compliant'].includes(v)) {
			return 'success';
		}
		if (['low', 'open', 'info'].includes(v)) {
			return 'accent';
		}
		return 'neutral';
	});
</script>

<span class="badge {tone}">{value}</span>

<style>
	.badge {
		display: inline-flex;
		align-items: center;
		padding: 2px 7px;
		border-radius: 4px;
		font-size: 0.72rem;
		font-weight: 600;
		letter-spacing: 0.01em;
		white-space: nowrap;
		border: 1px solid transparent;
	}

	.badge.danger {
		background: rgba(229, 72, 77, 0.14);
		color: #f87171;
		border-color: rgba(229, 72, 77, 0.28);
	}

	.badge.high {
		background: rgba(247, 107, 21, 0.14);
		color: #fb923c;
		border-color: rgba(247, 107, 21, 0.28);
	}

	.badge.warning {
		background: rgba(229, 160, 0, 0.14);
		color: #fbbf24;
		border-color: rgba(229, 160, 0, 0.28);
	}

	.badge.success {
		background: rgba(48, 164, 108, 0.14);
		color: #4ade80;
		border-color: rgba(48, 164, 108, 0.28);
	}

	.badge.accent {
		background: rgba(59, 130, 246, 0.14);
		color: #60a5fa;
		border-color: rgba(59, 130, 246, 0.28);
	}

	.badge.neutral {
		background: var(--bg-tertiary);
		color: var(--text-secondary);
		border-color: var(--border-color);
	}
</style>

