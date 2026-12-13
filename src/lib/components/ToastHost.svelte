<script lang="ts">
	import { toast } from '$lib/toast.svelte';
</script>

{#if toast.items.length > 0}
	<div class="toast-stack" aria-live="polite">
		{#each toast.items as item (item.id)}
			<div class="toast panel {item.kind}">
				<span>{item.message}</span>
				<button class="dismiss" onclick={() => toast.dismiss(item.id)}>✕</button>
			</div>
		{/each}
	</div>
{/if}

<style>
	.toast-stack {
		position: fixed;
		right: 20px;
		bottom: 20px;
		display: flex;
		flex-direction: column;
		gap: 8px;
		z-index: 80;
	}

	.toast {
		padding: 10px 14px;
		font-size: 0.82rem;
		display: flex;
		align-items: center;
		gap: 12px;
		min-width: 260px;
		justify-content: space-between;
	}

	.toast.success { border-left: 3px solid var(--success); }
	.toast.error { border-left: 3px solid var(--danger); }
	.toast.info { border-left: 3px solid var(--accent-primary); }

	.dismiss {
		background: transparent;
		color: var(--text-secondary);
		font-size: 0.78rem;
	}
</style>

