export type ToastVariant = 'info' | 'success' | 'warn' | 'error';

export interface ToastItem {
  id: string;
  title: string;
  description?: string;
  variant: ToastVariant;
  duration: number;
}

export interface ToastInput {
  title: string;
  description?: string;
  variant?: ToastVariant;
  duration?: number;
}

const MAX_TOASTS = 4;

let items = $state<ToastItem[]>([]);
const timers = new Map<string, ReturnType<typeof setTimeout>>();
let counter = 0;

function dismiss(id: string): void {
  const timer = timers.get(id);
  if (timer) {
    clearTimeout(timer);
    timers.delete(id);
  }
  items = items.filter((item) => item.id !== id);
}

function clear(): void {
  for (const timer of timers.values()) {
    clearTimeout(timer);
  }
  timers.clear();
  items = [];
}

function show(input: ToastInput): string {
  const id = `toast-${++counter}-${Date.now()}`;
  const duration = input.duration ?? 4200;
  const next: ToastItem = {
    id,
    title: input.title,
    description: input.description,
    variant: input.variant ?? 'info',
    duration
  };

  if (items.length >= MAX_TOASTS) {
    const oldest = items[0];
    if (oldest) dismiss(oldest.id);
  }

  items = [...items, next];

  if (duration > 0) {
    const timer = setTimeout(() => {
      dismiss(id);
    }, duration);
    timers.set(id, timer);
  }

  return id;
}

export const toast = {
  get items(): readonly ToastItem[] {
    return items;
  },
  show,
  dismiss,
  clear,
  info(title: string, description?: string, duration?: number): string {
    return show({ title, description, variant: 'info', duration });
  },
  success(title: string, description?: string, duration?: number): string {
    return show({ title, description, variant: 'success', duration });
  },
  warn(title: string, description?: string, duration?: number): string {
    return show({ title, description, variant: 'warn', duration });
  },
  error(title: string, description?: string, duration?: number): string {
    return show({ title, description, variant: 'error', duration });
  }
};
