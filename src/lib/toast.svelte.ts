export type ToastKind = 'info' | 'success' | 'error';

export interface ToastItem {
	id: number;
	kind: ToastKind;
	message: string;
}

class ToastStore {
	items = $state<ToastItem[]>([]);
	private seq = 1;

	push(message: string, kind: ToastKind = 'info', durationMs = 3500) {
		const id = this.seq++;
		this.items = [...this.items, { id, kind, message }];
		setTimeout(() => this.dismiss(id), durationMs);
	}

	dismiss(id: number) {
		this.items = this.items.filter((t) => t.id !== id);
	}
}

export const toast = new ToastStore();

