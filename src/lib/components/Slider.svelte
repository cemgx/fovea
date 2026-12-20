<script lang="ts">
  interface Props {
    label?: string;
    value: number;
    min?: number;
    max?: number;
    step?: number;
    unit?: string;
    formatValue?: (value: number) => string;
    disabled?: boolean;
    onchange?: (value: number) => void;
    id?: string;
    class?: string;
  }

  let {
    label,
    value = $bindable(),
    min = 0,
    max = 100,
    step = 1,
    unit = '',
    formatValue,
    disabled = false,
    onchange,
    id,
    class: className = ''
  }: Props = $props();

  const ratio = $derived(
    max > min ? Math.min(1, Math.max(0, (value - min) / (max - min))) : 0
  );

  const displayText = $derived(
    formatValue ? formatValue(value) : `${value}${unit}`
  );

  function handleInput(event: Event) {
    const next = Number((event.currentTarget as HTMLInputElement).value);
    value = next;
    onchange?.(next);
  }
</script>

<div class="fovea-slider {disabled ? 'is-disabled' : ''} {className}">
  {#if label}
    <div class="slider-header">
      <label class="slider-label" for={id}>{label}</label>
      <span class="slider-value tabular-nums">{displayText}</span>
    </div>
  {/if}

  <div class="slider-control">
    <div class="slider-track" aria-hidden="true">
      <div class="slider-fill" style="transform: scaleX({ratio});"></div>
    </div>
    <input
      {id}
      type="range"
      class="slider-input"
      {min}
      {max}
      {step}
      {value}
      {disabled}
      oninput={handleInput}
    />
  </div>
</div>

<style>
  .fovea-slider {
    display: flex;
    flex-direction: column;
    gap: 8px;
    width: 100%;
  }

  .is-disabled {
    opacity: 0.45;
  }

  .slider-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .slider-label {
    font-size: var(--text-sm);
    font-weight: 550;
    letter-spacing: -0.01em;
    color: var(--text-primary);
  }

  .slider-value {
    font-size: var(--text-xs);
    font-weight: 600;
    color: var(--text-secondary);
    padding: 2px 8px;
    border-radius: var(--radius-pill);
    background-color: var(--bg-input);
  }

  .slider-control {
    position: relative;
    display: flex;
    align-items: center;
    height: 22px;
  }

  .slider-track {
    position: absolute;
    left: 0;
    right: 0;
    height: 5px;
    border-radius: var(--radius-pill);
    background-color: var(--bg-input);
    overflow: hidden;
    pointer-events: none;
  }

  /* Pure GPU scaleX fill */
  .slider-fill {
    width: 100%;
    height: 100%;
    background-color: var(--accent);
    transform-origin: left center;
    will-change: transform;
  }

  .slider-input {
    position: relative;
    z-index: 1;
    width: 100%;
    height: 22px;
    margin: 0;
    background: transparent;
    -webkit-appearance: none;
    appearance: none;
    cursor: pointer;
  }

  .slider-input:disabled {
    cursor: not-allowed;
  }

  .slider-input::-webkit-slider-thumb {
    -webkit-appearance: none;
    appearance: none;
    width: 18px;
    height: 18px;
    border-radius: var(--radius-pill);
    background-color: #ffffff;
    border: 1.5px solid var(--border-strong);
    box-shadow: var(--shadow-thumb);
    transform: scale(1);
    transition: transform var(--dur-fast) var(--ease-out);
  }

  .slider-input:hover:not(:disabled)::-webkit-slider-thumb {
    transform: scale(1.1);
  }

  .slider-input:active:not(:disabled)::-webkit-slider-thumb {
    transform: scale(0.96);
  }

  .slider-input::-moz-range-thumb {
    width: 18px;
    height: 18px;
    border-radius: var(--radius-pill);
    background-color: #ffffff;
    border: 1.5px solid var(--border-strong);
    box-shadow: var(--shadow-thumb);
    transition: transform var(--dur-fast) var(--ease-out);
  }

  .slider-input:focus-visible {
    outline: none;
  }

  .slider-input:focus-visible::-webkit-slider-thumb {
    box-shadow: 0 0 0 3px var(--accent-ring), var(--shadow-thumb);
  }
</style>
