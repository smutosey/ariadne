<script lang="ts">
  import { Monitor, Moon, Sun } from '@lucide/svelte'
  import { choice, options, setTheme } from './theme'
  import { language, languages, t } from './i18n'
  const modes={system:'System',light:'Light',dark:'Dark'}
  let {light=false}: {light?:boolean}=$props()
</script>

<div class={["preferences",{light}]}>
  <label class="theme" title={$t('Theme')+' · '+$t(modes[$choice])}>
    {#if $choice==='system'}<Monitor size={16}/>{:else if $choice==='dark'}<Moon size={16}/>{:else}<Sun size={16}/>{/if}
    <select data-theme-picker aria-label={$t('Theme')} value={$choice} onchange={event=>setTheme(event.currentTarget.value)}>
      {#each options as mode}<option value={mode}>{$t(modes[mode])}</option>{/each}
    </select>
  </label>
  <div class="language" role="group" aria-label={$t('Language')}>
    {#each languages as code}
      <button type="button" lang={code} aria-pressed={$language === code}
        onclick={() => $language = code}>{code.toUpperCase()}</button>
    {/each}
  </div>
</div>

<style>
  .preferences { display:flex; align-items:center; gap:8px; --panel:var(--rail-surface); --text:var(--rail-text) }
  .preferences.light { --panel:var(--disabled); --text:var(--ink) }
  .theme { position:relative; flex:none }
  .theme :global(svg) { pointer-events:none; position:absolute; left:10px; top:50%; transform:translateY(-50%); color:var(--text) }
  .theme select { margin:0; width:auto; height:34px; min-height:34px; border-radius:9px; padding:0 6px 0 30px; color:var(--text); background:var(--panel); border:1px solid transparent; font-size:12px; font-weight:550 }
  .preferences:not(.light) select { color-scheme:dark }
  .preferences:not(.light) select:focus-visible { outline-color:var(--thread-light) }
  @media(max-width:900px){
    .theme select { width:42px; height:40px; padding:0; appearance:none; text-indent:-1000px }
    .theme option { text-indent:0 }
    .theme :global(svg) { left:13px }
  }
  @media(max-width:400px){
    .preferences { gap:4px }
    .theme select { width:36px }
    .theme :global(svg) { left:10px }
  }
  .language { display:flex; flex-wrap:wrap; width:fit-content; gap:3px; border-radius:9px; padding:3px; background:var(--rail-surface) }
  button { padding:4px 8px; min-height:28px; border-radius:6px; background:transparent; color:var(--rail-text); font-size:12px }
  button:hover:enabled { background:var(--rail-hover) }
  button[aria-pressed=true], button[aria-pressed=true]:hover:enabled { background:#fff; color:var(--rail) }
  .light .language { background:var(--disabled); box-shadow:inset 0 0 0 1px var(--line) }
  .light button { color:var(--muted); min-width:35px }
  .light button:hover:enabled { color:var(--ink); background:var(--paper) }
  .light button[aria-pressed=true] { background:var(--language-bg); color:var(--language-text); box-shadow:0 1px 3px #281f2722 }
  @media(max-width:760px) {
    .light button { min-width:38px; min-height:34px }
  }
</style>
