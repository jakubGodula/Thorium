<script lang="ts">
	import type { Snippet } from 'svelte';

	let {
		open,
		title,
		subtitle,
		onClose,
		children,
		footer
	}: {
		open: boolean;
		title: string;
		subtitle?: string;
		onClose: () => void;
		children: Snippet;
		footer?: Snippet;
	} = $props();

	function handleKeydown(e: KeyboardEvent) {
		if (open && e.key === 'Escape') {
			onClose();
		}
	}
</script>

<svelte:window onkeydown={handleKeydown} />

{#if open}
	<!-- svelte-ignore a11y_click_events_have_key_events -->
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<div class="drawer-backdrop" onclick={onClose}>
		<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
		<aside class="drawer panel" onclick={(e) => e.stopPropagation()}>
			<div class="drawer-header">
				<div>
					<h2>{title}</h2>
					{#if subtitle}
						<p class="drawer-sub">{subtitle}</p>
					{/if}
				</div>
				<button class="close-btn" onclick={onClose} aria-label="Close drawer">✕</button>
			</div>

			<div class="drawer-body">
				{@render children()}
			</div>

			{#if footer}
				<div class="drawer-footer">
					{@render footer()}
				</div>
			{/if}
		</aside>
	</div>
{/if}

<style>
	.drawer-backdrop {
		position: fixed;
		inset: 0;
		background: rgba(5, 7, 11, 0.65);
		display: flex;
		justify-content: flex-end;
		z-index: 60;
	}

	.drawer {
		width: min(540px, 94vw);
		height: 100vh;
		border-radius: 0;
		border-top: none;
		border-right: none;
		border-bottom: none;
		display: flex;
		flex-direction: column;
	}

	.drawer-header {
		display: flex;
		justify-content: space-between;
		align-items: flex-start;
		gap: 12px;
		padding: 18px 20px;
		border-bottom: 1px solid var(--border-color);
	}

	.drawer-header h2 {
		font-size: 1.05rem;
	}

	.drawer-sub {
		font-size: 0.8rem;
		color: var(--text-secondary);
		margin-top: 3px;
	}

	.close-btn {
		background: transparent;
		color: var(--text-secondary);
		font-size: 1rem;
		padding: 4px 8px;
		border-radius: 6px;
	}

	.close-btn:hover {
		background: var(--bg-tertiary);
		color: var(--text-primary);
	}

	.drawer-body {
		flex: 1;
		overflow-y: auto;
		padding: 18px 20px;
		display: flex;
		flex-direction: column;
		gap: 16px;
	}

	.drawer-footer {
		padding: 14px 20px;
		border-top: 1px solid var(--border-color);
		display: flex;
		gap: 8px;
		justify-content: flex-end;
		flex-wrap: wrap;
	}
</style>
