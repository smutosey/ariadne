<script lang="ts">
  let { size = 35 }: { size?: number } = $props()
</script>
<div class="brand">
  <svg width={size} height={size} viewBox="0 0 36 36" aria-hidden="true">
    <g fill="none" stroke="var(--thread)" stroke-width="3.1" stroke-linecap="round" stroke-linejoin="round">
      <path d="M3 29 15 6a3.4 3.4 0 0 1 6 0l11 21a2 2 0 0 1-2 3H14c-2 0-3-1.6-2-3.5L18 15l4.8 9H4"/>
    </g>
    <circle cx="4" cy="24" r="2.5" fill="#ffe6eb"/>
  </svg>
  Ariadne
</div>
