<script lang="ts">
  interface Props {
    variant: 'before' | 'after';
  }

  let { variant }: Props = $props();
</script>

<div class="artwork-wrap variant-{variant}" aria-hidden="true">
  <svg
    class="artwork-svg"
    viewBox="0 0 960 600"
    preserveAspectRatio="xMidYMid slice"
    xmlns="http://www.w3.org/2000/svg"
  >
    <defs>
      <linearGradient id="sky-{variant}" x1="0%" y1="0%" x2="0%" y2="100%">
        <stop offset="0%" stop-color="#14181F" />
        <stop offset="52%" stop-color="#222A35" />
        <stop offset="100%" stop-color="#0E1116" />
      </linearGradient>

      <linearGradient id="monolith-a-{variant}" x1="0%" y1="0%" x2="100%" y2="100%">
        <stop offset="0%" stop-color="#D4D8DF" />
        <stop offset="55%" stop-color="#9BA3AF" />
        <stop offset="100%" stop-color="#535B67" />
      </linearGradient>

      <linearGradient id="monolith-b-{variant}" x1="0%" y1="0%" x2="0%" y2="100%">
        <stop offset="0%" stop-color="#F2ECE1" />
        <stop offset="100%" stop-color="#8A8277" />
      </linearGradient>

      <linearGradient id="sun-strip-{variant}" x1="0%" y1="0%" x2="100%" y2="0%">
        <stop offset="0%" stop-color="#E5B97B" stop-opacity="0.0" />
        <stop offset="50%" stop-color="#F0CFA0" stop-opacity="0.72" />
        <stop offset="100%" stop-color="#E5B97B" stop-opacity="0.0" />
      </linearGradient>

      <radialGradient id="lens-glass-{variant}" cx="38%" cy="34%" r="68%">
        <stop offset="0%" stop-color="#5A7EA6" stop-opacity="0.55" />
        <stop offset="48%" stop-color="#1A2636" stop-opacity="0.92" />
        <stop offset="100%" stop-color="#090D12" />
      </radialGradient>

      <pattern
        id="fine-grid-{variant}"
        width="24"
        height="24"
        patternUnits="userSpaceOnUse"
      >
        <path
          d="M 24 0 L 0 0 0 24"
          fill="none"
          stroke="rgba(255,255,255,0.06)"
          stroke-width="1"
        />
      </pattern>
    </defs>

    <!-- Studio backdrop -->
    <rect width="960" height="600" fill="url(#sky-{variant})" />
    <rect width="960" height="600" fill="url(#fine-grid-{variant})" />

    <!-- Subtle warm horizon reflection -->
    <rect x="0" y="378" width="960" height="2" fill="url(#sun-strip-{variant})" />
    <rect x="0" y="380" width="960" height="220" fill="#0B0E13" fill-opacity="0.72" />

    <!-- Architectural brutalist studio forms with crisp louver ribs -->
    <g>
      <!-- Left tower -->
      <polygon points="110,380 110,145 256,118 256,380" fill="url(#monolith-a-{variant})" />
      <polygon points="256,380 256,118 318,140 318,380" fill="#3B424D" />
      {#each Array.from({ length: 14 }, (_, i) => i) as idx (idx)}
        <line
          x1="126"
          y1={164 + idx * 14}
          x2="242"
          y2={148 + idx * 14}
          stroke="#1C2129"
          stroke-width="2"
          stroke-opacity="0.55"
        />
      {/each}

      <!-- Sunlit warm center blade -->
      <polygon points="628,380 628,158 738,136 738,380" fill="url(#monolith-b-{variant})" />
      <polygon points="738,380 738,136 818,162 818,380" fill="#393632" />
      {#each Array.from({ length: 12 }, (_, i) => i) as idx (idx)}
        <line
          x1="644"
          y1={174 + idx * 16}
          x2="722"
          y2={159 + idx * 16}
          stroke="#2A2622"
          stroke-width="1.5"
          stroke-opacity="0.45"
        />
      {/each}
    </g>

    <!-- Precision optical lens centerpiece (high-frequency detail test) -->
    <g transform="translate(480, 290)">
      <circle r="136" fill="#111419" stroke="#5A6370" stroke-width="2" />
      <circle r="126" fill="none" stroke="#9AA3B0" stroke-width="1" stroke-dasharray="3 5" />
      <circle r="112" fill="#171B22" stroke="#343B46" stroke-width="1.5" />
      <circle r="92" fill="url(#lens-glass-{variant})" stroke="#738296" stroke-width="1.2" />

      <!-- Concentric optical calibration rings -->
      <circle r="72" fill="none" stroke="rgba(255,255,255,0.22)" stroke-width="0.9" />
      <circle r="52" fill="none" stroke="rgba(255,255,255,0.28)" stroke-width="0.9" />
      <circle r="32" fill="none" stroke="rgba(255,255,255,0.36)" stroke-width="1" />
      <circle r="10" fill="none" stroke="#F0CFA0" stroke-width="1.5" />
      <circle r="2.5" fill="#FFFFFF" />

      <!-- Crosshair ticks -->
      <line x1="-112" y1="0" x2="-38" y2="0" stroke="rgba(255,255,255,0.25)" stroke-width="1" />
      <line x1="38" y1="0" x2="112" y2="0" stroke="rgba(255,255,255,0.25)" stroke-width="1" />
      <line x1="0" y1="-112" x2="0" y2="-38" stroke="rgba(255,255,255,0.25)" stroke-width="1" />
      <line x1="0" y1="38" x2="0" y2="112" stroke="rgba(255,255,255,0.25)" stroke-width="1" />

      <!-- Specular catchlight -->
      <ellipse cx="-26" cy="-28" rx="18" ry="8" transform="rotate(-32 -26 -28)" fill="#FFFFFF" fill-opacity="0.22" />
    </g>

    <!-- Optical resolution chart bars (bottom corners — makes sharpness delta unmistakable) -->
    <g transform="translate(56, 444)" opacity="0.9">
      {#each Array.from({ length: 16 }, (_, i) => i) as idx (idx)}
        <rect x={idx * 7} y="0" width="3" height="44" fill="#E5E9F0" fill-opacity={idx % 2 === 0 ? 0.9 : 0.45} />
      {/each}
      <text
        x="0"
        y="68"
        fill="#CBD3DF"
        font-family="Inter Variable, Inter, sans-serif"
        font-size="13"
        font-weight="600"
        letter-spacing="1.8"
      >
        FOVEA OPTICAL PLATE · 1:1 PIXEL DETAIL
      </text>
      <text
        x="0"
        y="88"
        fill="#8E97A6"
        font-family="Cascadia Code, monospace"
        font-size="11"
        letter-spacing="0.8"
      >
        3840 × 2160 · REC.709 · 10-BIT HEVC · 60.00 FPS
      </text>
    </g>

    <!-- Fine micro-grid calibration bars on right -->
    <g transform="translate(740, 446)" opacity="0.88">
      {#each Array.from({ length: 11 }, (_, i) => i) as idx (idx)}
        <rect x="0" y={idx * 6} width="160" height="2" fill="#E5E9F0" fill-opacity={0.25 + idx * 0.06} />
      {/each}
      <text
        x="160"
        y="88"
        text-anchor="end"
        fill="#E5B97B"
        font-family="Cascadia Code, monospace"
        font-size="12"
        font-weight="600"
      >
        {variant === 'after' ? 'UHD 4K · SHARP' : 'HD 720P · SOFT'}
      </text>
    </g>
  </svg>
</div>

<style>
  .artwork-wrap {
    width: 100%;
    height: 100%;
    overflow: hidden;
    background-color: #0e1116;
  }

  .artwork-svg {
    display: block;
    width: 100%;
    height: 100%;
  }

  /* Simulate authentic lower-resolution softness & reduced micro-contrast on Before side */
  .variant-before .artwork-svg {
    filter: blur(2.6px) contrast(0.92) saturate(0.84);
    transform: scale(1.015);
  }

  .variant-after .artwork-svg {
    filter: contrast(1.05) saturate(1.04);
  }
</style>
