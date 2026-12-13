<script lang="ts">
	export interface KpiItem {
		label: string;
		value: string | number;
		tone?: 'default' | 'danger' | 'warning' | 'success' | 'accent';
		hint?: string;
	}

	let { items }: { items: KpiItem[] } = $props();
</script>

<section class="kpi-grid">
	{#each items as item}
		<div class="panel kpi-card">
			<div class="kpi-label">{item.label}</div>
			<div class="kpi-value mono {item.tone ?? 'default'}">{item.value}</div>
			{#if item.hint}
				<div class="kpi-hint">{item.hint}</div>
			{/if}
		</div>
	{/each}
</section>

<style>
	.kpi-grid {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
		gap: 12px;
	}

	.kpi-card {
		padding: 14px 16px;
		display: flex;
		flex-direction: column;
		gap: 4px;
	}

	.kpi-label {
		font-size: 0.74rem;
		font-weight: 500;
		color: var(--text-secondary);
		text-transform: uppercase;
		letter-spacing: 0.04em;
	}

	.kpi-value {
		font-size: 1.55rem;
		font-weight: 600;
		line-height: 1.2;
	}

	.kpi-value.danger { color: var(--danger); }
	.kpi-value.warning { color: var(--warning); }
	.kpi-value.success { color: var(--success); }
	.kpi-value.accent { color: var(--accent-secondary); }

	.kpi-hint {
		font-size: 0.74rem;
		color: var(--text-secondary);
	}
</style>

