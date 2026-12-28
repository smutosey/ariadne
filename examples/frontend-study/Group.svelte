<script lang="ts">
  let any = $state(false)
  let ru = $state(false)
</script>
<button id="op" onclick={() => any = !any}>{ru ? (any ? 'ИЛИ' : 'И') : (any ? 'OR' : 'AND')}</button>
<button id="locale" onclick={() => ru = !ru}>EN / RU</button>
