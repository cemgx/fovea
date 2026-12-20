<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Upload } from 'lucide-svelte';

  interface Props {
    title: string;
    subtitle?: string;
    activeTitle?: string;
    accept?: string;
    multiple?: boolean;
    disabled?: boolean;
    onfiles?: (files: File[]) => void;
    preview?: Snippet;
    actions?: Snippet;
    class?: string;
  }

  let {
    title,
    subtitle,
    activeTitle,
    accept = 'video/*,image/*',
    multiple = false,
    disabled = false,
    onfiles,
    preview,
    actions,
    class: className = ''
  }: Props = $props();

  let dragDepth = $state(0);
  let inputEl = $state<HTMLInputElement | null>(null);

  const isDragActive = $derived(dragDepth > 0 && !disabled);

  function openPicker() {
    if (disabled) return;
    inputEl?.click();
  }

  function handleDragEnter(event: DragEvent) {
    event.preventDefault();
    if (disabled) return;
    dragDepth += 1;
  }

  function handleDragOver(event: DragEvent) {
    event.preventDefault();
    if (event.dataTransfer) {
      event.dataTransfer.dropEffect = disabled ? 'none' : 'copy';
    }
  }

  function handleDragLeave(event: DragEvent) {
    event.preventDefault();
    if (disabled) return;
    dragDepth = Math.max(0, dragDepth - 1);
  }

  function handleDrop(event: DragEvent) {
    event.preventDefault();
    dragDepth = 0;
    if (disabled) return;
    const files = Array.from(event.dataTransfer?.files ?? []);
    if (files.length > 0) {
      onfiles?.(multiple ? files : [files[0]]);
    }
  }

  function handleFileChange(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const files = Array.from(input.files ?? []);
    if (files.length > 0) {
      onfiles?.(multiple ? files : [files[0]]);
    }
    input.value = '';
  }
</script>

<div
  class="fovea-dropzone {isDragActive ? 'is-active' : ''} {disabled ? 'is-disabled' : ''} {className}"
  role="region"
  aria-label={title}
  ondragenter={handleDragEnter}
  ondragover={handleDragOver}
  ondragleave={handleDragLeave}
  ondrop={handleDrop}
>
  <!-- Crisp SVG dashed border (Higgsfield studio aesthetic) -->
  <svg class="dropzone-border" aria-hidden="true" preserveAspectRatio="none">
    <rect
      x="1"
      y="1"
      width="calc(100% - 2px)"
      height="calc(100% - 2px)"
      rx="19"
      ry="19"
      fill="none"
      stroke-width="1.5"
      stroke-dasharray="7 6"
      vector-effect="non-scaling-stroke"
    />
  </svg>

  <input
    bind:this={inputEl}
    type="file"
    class="sr-input"
    {accept}
    {multiple}
    {disabled}
    onchange={handleFileChange}
    tabindex="-1"
  />

  {#if preview}
    <div class="dropzone-preview">
      {@render preview()}
    </div>
  {/if}

  <div class="dropzone-body">
    <div class="dropzone-icon" aria-hidden="true">
      <Upload size={20} strokeWidth={1.75} />
    </div>

    <div class="dropzone-copy">
      <p class="dropzone-title">{isDragActive && activeTitle ? activeTitle : title}</p>
      {#if subtitle}
        <p class="dropzone-subtitle">{subtitle}</p>
      {/if}
    </div>

    {#if actions}
      <div class="dropzone-actions">
        {@render actions()}
      </div>
    {:else}
      <button type="button" class="dropzone-browse" onclick={openPicker} {disabled}>
        {title}
      </button>
    {/if}
  </div>
</div>

<style>
  .fovea-dropzone {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    padding: var(--space-5);
    border-radius: var(--radius-2xl);
    background-color: var(--bg-card);
    transition:
      background-color var(--dur-fast) var(--ease-out),
      transform var(--dur-fast) var(--ease-out);
  }

  .dropzone-border {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
    overflow: visible;
  }

  .dropzone-border rect {
    stroke: var(--border-strong);
    transition: stroke var(--dur-fast) var(--ease-out);
  }

  .fovea-dropzone:hover .dropzone-border rect {
    stroke: var(--accent-tertiary);
  }

  .fovea-dropzone:hover .dropzone-icon {
    border-color: var(--accent-tertiary);
    color: var(--accent-tertiary-text);
  }

  .fovea-dropzone.is-active {
    background-color: var(--accent-soft);
    transform: scale(0.996);
  }

  .fovea-dropzone.is-active .dropzone-border rect {
    stroke: var(--accent);
  }

  .is-disabled {
    opacity: 0.5;
    pointer-events: none;
  }

  .sr-input {
    position: absolute;
    width: 1px;
    height: 1px;
    opacity: 0;
    pointer-events: none;
  }

  .dropzone-preview {
    width: 100%;
  }

  .dropzone-body {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
  }

  .dropzone-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 44px;
    height: 44px;
    border-radius: var(--radius-lg);
    background-color: var(--bg-input);
    border: 1px solid var(--border-hairline);
    color: var(--text-primary);
    transition: transform var(--dur-fast) var(--ease-out), color var(--dur-fast) var(--ease-out);
  }

  .fovea-dropzone.is-active .dropzone-icon {
    transform: translateY(-2px) scale(1.04);
    color: var(--accent-text);
  }

  .dropzone-copy {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-width: 420px;
  }

  .dropzone-title {
    margin: 0;
    font-size: var(--text-base);
    font-weight: 600;
    letter-spacing: -0.015em;
    color: var(--text-primary);
  }

  .dropzone-subtitle {
    margin: 0;
    font-size: var(--text-xs);
    color: var(--text-secondary);
    line-height: 1.5;
  }

  .dropzone-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    margin-top: var(--space-1);
  }

  .dropzone-browse {
    height: 36px;
    padding: 0 16px;
    border-radius: var(--radius-lg);
    border: 1px solid var(--border-hairline);
    background-color: var(--bg-elevated);
    color: var(--text-primary);
    font-size: var(--text-sm);
    font-weight: 550;
  }
</style>
