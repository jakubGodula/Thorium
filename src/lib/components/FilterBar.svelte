<script lang="ts">
	let {
		options,
		selected = $bindable(),
		search = $bindable(''),
		searchPlaceholder = 'Filter...',
		countLabel = ''
	}: {
		options: string[];
		selected: string;
		search?: string;
		searchPlaceholder?: string;
		countLabel?: string;
	} = $props();
</script>

<div class="filter-bar">
	<div class="pills">
		{#each options as opt}
			<button
				class="pill"
				class:active={selected === opt}
				onclick={() => (selected = opt)}
			>
				{opt}
			</button>
		{/each}
	</div>

	<div class="right-controls">
		{#if searchPlaceholder}
			<input
				class="search-input"
				type="text"
				bind:value={search}
				placeholder={searchPlaceholder}
			/>
		{/if}
		{#if countLabel}
			<span class="count-label mono">{countLabel}</span>
		{/if}
	</div>
</div>

<style>
	.filter-bar {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 12px;
		flex-wrap: wrap;
	}

	.pills {
		display: flex;
		gap: 4px;
		background: var(--bg-secondary);
		border: 1px solid var(--border-color);
		padding: 3px;
		border-radius: 7px;
	}

	.pill {
		background: transparent;
		color: var(--text-secondary);
		font-size: 0.78rem;
		font-weight: 500;
		padding: 4px 10px;
		border-radius: 5px;
	}

	.pill:hover {
		color: var(--text-primary);
	}

	.pill.active {
		background: var(--bg-tertiary);
		color: var(--text-primary);
		border: 1px solid #2d374b;
	}

	.right-controls {
		display: flex;
		align-items: center;
		gap: 10px;
	}

	.search-input {
		background: var(--bg-secondary);
		border: 1px solid var(--border-color);
		border-radius: 6px;
		padding: 6px 10px;
		color: var(--text-primary);
		font-size: 0.82rem;
		min-width: 220px;
		outline: none;
	}

	.search-input:focus {
		border-color: var(--accent-primary);
	}

	.count-label {
		font-size: 0.76rem;
		color: var(--text-secondary);
	}
</style>

