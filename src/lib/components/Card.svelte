<script lang="ts">
  import type { Snippet } from 'svelte';

  export type CardVariant = 'default' | 'elevated' | 'glass';
  export type CardPadding = 'none' | 'sm' | 'md' | 'lg';

  interface Props {
    variant?: CardVariant;
    padding?: CardPadding;
    class?: string;
    header?: Snippet;
    footer?: Snippet;
    children?: Snippet;
  }

  let {
    variant = 'default',
    padding = 'md',
    class: className = '',
    header,
    footer,
    children
  }: Props = $props();
</script>

<section class="fovea-card variant-{variant} pad-{padding} {className}">
  {#if header}
    <header class="card-header">
      {@render header()}
    </header>
  {/if}

  <div class="card-body">
    {@render children?.()}
  </div>

  {#if footer}
    <footer class="card-footer">
      {@render footer()}
    </footer>
  {/if}
</section>

<style>
  .fovea-card {
    display: flex;
    flex-direction: column;
    flex-shrink: 0;
    border-radius: var(--radius-xl);
    border: 1px solid var(--border-hairline);
    overflow: visible;
  }

  .variant-default {
    background-color: var(--bg-card);
  }

  .variant-elevated {
    background-color: var(--bg-elevated);
  }

  .variant-glass {
    background-color: var(--bg-panel);
    backdrop-filter: blur(20px);
    -webkit-backdrop-filter: blur(20px);
  }

  .pad-none .card-body {
    padding: 0;
  }

  .pad-sm .card-body {
    padding: var(--space-3);
  }

  .pad-md .card-body {
    padding: var(--space-5);
  }

  .pad-lg .card-body {
    padding: var(--space-6);
  }

  .card-header {
    padding: var(--space-4) var(--space-5);
    border-bottom: 1px solid var(--border-hairline);
    border-radius: var(--radius-xl) var(--radius-xl) 0 0;
  }

  .card-footer {
    padding: var(--space-4) var(--space-5);
    border-top: 1px solid var(--border-hairline);
    background-color: var(--bg-input);
    border-radius: 0 0 var(--radius-xl) var(--radius-xl);
  }
</style>
