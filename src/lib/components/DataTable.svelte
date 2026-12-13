<script module lang="ts">
	export interface TableColumn {
		key: string;
		label: string;
		width?: string;
	}
</script>

<script lang="ts" generics="T">
	import type { Snippet } from 'svelte';

	let {
		columns,
		rows,
		emptyText = 'No matching records.',
		onRowClick,
		row
	}: {
		columns: TableColumn[];
		rows: T[];
		emptyText?: string;
		onRowClick?: (item: T) => void;
		row: Snippet<[T]>;
	} = $props();
</script>

<div class="panel table-wrap">
	<table>
		<thead>
			<tr>
				{#each columns as col}
					<th style={col.width ? `width: ${col.width}` : undefined}>{col.label}</th>
				{/each}
			</tr>
		</thead>
		<tbody>
			{#if rows.length === 0}
				<tr>
					<td colspan={columns.length} class="empty-cell">{emptyText}</td>
				</tr>
			{:else}
				{#each rows as item}
					<tr
						class:clickable={Boolean(onRowClick)}
						onclick={() => onRowClick?.(item)}
					>
						{@render row(item)}
					</tr>
				{/each}
			{/if}
		</tbody>
	</table>
</div>

<style>
	.table-wrap {
		overflow-x: auto;
	}

	table {
		width: 100%;
		border-collapse: collapse;
		font-size: 0.84rem;
	}

	th {
		text-align: left;
		padding: 10px 14px;
		font-size: 0.72rem;
		font-weight: 600;
		text-transform: uppercase;
		letter-spacing: 0.04em;
		color: var(--text-secondary);
		border-bottom: 1px solid var(--border-color);
		background: var(--bg-secondary);
	}

	tbody tr {
		border-bottom: 1px solid var(--border-color);
	}

	tbody tr:last-child {
		border-bottom: none;
	}

	tbody tr.clickable {
		cursor: pointer;
	}

	tbody tr.clickable:hover {
		background: var(--bg-tertiary);
	}

	tbody :global(td) {
		padding: 10px 14px;
		vertical-align: middle;
	}

	.empty-cell {
		text-align: center;
		color: var(--text-secondary);
		padding: 28px 14px;
	}
</style>
