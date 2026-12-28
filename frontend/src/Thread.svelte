<script lang="ts">
  const rings = Array.from({ length: 12 }, (_, i) => i)
</script>
<svg viewBox="0 0 440 440" fill="none" aria-hidden="true">
  <g stroke="currentColor">
    {#each rings as i}
      <circle cx="220" cy="220" r={42+i*14} pathLength="100" stroke-width="2"
        stroke-dasharray="24 1 15 1 27 1 30 1" transform={'rotate(' + i*47 + ' 220 220)'}/>
    {/each}
    {#each Array(40) as _, i}
      <path d="M220 2v5" transform={'rotate(' + i*9 + ' 220 220)'}/>
    {/each}
  </g>
  <g stroke="var(--thread)" stroke-width="6" stroke-linecap="round">
    <path d="M220 430v-63a147 147 0 1 0-147-147h56a91 91 0 1 1 91 91v-42a49 49 0 0 1 0-98v49"/>
    <circle cx="220" cy="220" r="7" fill="var(--thread)"/>
    <circle cx="220" cy="430" r="6" fill="var(--rail)"/>
  </g>
</svg>
