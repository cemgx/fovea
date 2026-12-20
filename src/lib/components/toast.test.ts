import { describe, expect, it } from 'vitest';
import { toast } from './toast.svelte.js';

describe('toast store', () => {
  it('adds and dismisses notifications cleanly', () => {
    toast.clear();
    const id = toast.success('Done', 'Saved output', 0);
    expect(toast.items.length).toBe(1);
    expect(toast.items[0]?.title).toBe('Done');
    expect(toast.items[0]?.variant).toBe('success');

    toast.dismiss(id);
    expect(toast.items.length).toBe(0);
  });
});
