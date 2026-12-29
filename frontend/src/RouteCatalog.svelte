<script lang="ts">
  import {Check, CircleAlert} from '@lucide/svelte'
  import type { Snippet } from 'svelte'
  import {t} from './i18n'
  import {metadataDraft,metadataProblem,type Draft} from './workspace'

  let {draft=$bindable(),children}:{draft:Draft,children:Snippet}=$props()
  type Route=Draft['routes'][number]
  let query=$state(''), missing=$state(false)
  let selected=$state<Route>()
  const rows=$derived(draft.routes)
  const described=$derived(rows.filter(r=>r.metadata.description.trim()).length)
  const invalid=$derived(rows.find(r=>metadataProblem(r.metadata)))
  const shown=$derived(rows.filter(r=>
    (!missing || !r.metadata.description.trim()) &&
    [r.name,...Object.values(r.metadata)].some(v=>v.toLowerCase().includes(query.trim().toLowerCase()))
  ))
  // Changing the filter updates the list but never remounts an editor while typing.
  const current=$derived(selected && rows.includes(selected) ? selected : shown[0])
  const data=$derived(current?.metadata)
  const problem=$derived(data ? metadataProblem(data) : '')
  function filter(text:string, onlyMissing:boolean) {
    query=text
    missing=onlyMissing
    if (!shown.includes(current)) selected=shown[0]
  }
  function select(r:Route) {
    selected=r
    if (!shown.includes(r)) { missing=false;query='' }
  }
  function clear(r:Route) {
    if(confirm($t('Clear the name, description and phrases for {route}? The route and its Jira fields will stay.',{route:r.name})))
      r.metadata=metadataDraft()
  }
</script>

<section id="route-catalog" tabindex="-1">
  <div class="row">
    <h2><span class="step-number" aria-hidden="true">4</span>{$t('Route descriptions')}</h2>
    <small class="coverage">{$t('Described routes')} {described} / {rows.length}</small>
  </div>
  <p>{$t('Optional. Select a route, describe typical requests and distinguish them from similar cases. Qwen uses this guidance after training. Operators see the display name alongside the route ID.')}</p>
  <div class="catalog">
    <div class="list">
      <label>{$t('Find a route')}
        <input id="catalog-search" type="search" value={query} placeholder={$t('ID, name or phrase')}
          onkeydown={e=>{if(e.key==='Enter')e.preventDefault()}} oninput={e=>filter(e.currentTarget.value,missing)}/>
      </label>
      <label class="inline"><input id="catalog-missing" type="checkbox" checked={missing} onchange={e=>filter(query,e.currentTarget.checked)}/>{$t('Missing descriptions only')}</label>
      <div class="choices">
        {#each shown as r (r)}
          <button type="button" class="choice" data-route-id={r.name} aria-pressed={current===r} onclick={()=>select(r)}>
            <span>{r.metadata.name.trim() || r.name || $t('New route')}{#if r.metadata.name.trim()}<small>{r.name}</small>{/if}</span>
            {#if metadataProblem(r.metadata)}<CircleAlert size={16} aria-label={$t('Check input')}/>
            {:else if r.metadata.description.trim()}<Check size={16} aria-label={$t('Description added')}/>{/if}
          </button>
        {:else}
          <small>{$t('No matching routes.')}</small>
        {/each}
      </div>
    </div>
    {#if current && data}
      <div class="editor" onfocusin={()=>selected=current}>
        <div class="row">
          <strong>{$t('Route ID')} · {current.name||$t('New route')}</strong>
          <button id="catalog-clear" type="button" class="link" disabled={!Object.values(data).some(Boolean)} onclick={()=>clear(current)}>{$t('Clear description')}</button>
        </div>
        <label>{$t('Display name')}
          <input id="catalog-name" bind:value={data.name} placeholder={$t('Remote access')}/>
        </label>
        <label>{$t('When to use this route')}
          <textarea id="catalog-description" rows="3" bind:value={data.description} placeholder={$t('Employees cannot connect to the company network from outside the office.')}></textarea>
        </label>
        <small class="counter">{[...data.description.trim()].length} / 1000</small>
        <div class="terms">
          <label>{$t('Keywords')}
            <textarea id="catalog-keywords" rows="3" bind:value={data.keywords} aria-describedby="catalog-hint" placeholder={$t('VPN tunnel')}></textarea>
          </label>
          <label>{$t('Exclude from this route')}
            <textarea id="catalog-exclude" rows="3" bind:value={data.exclude} aria-describedby="catalog-hint" placeholder={$t('Password resets')}></textarea>
          </label>
        </div>
        <small id="catalog-hint">{$t('One phrase per line, up to 12 per list and 120 characters each. Exclusions guide Qwen without changing routing rules.')}</small>
        {#if problem}<div role="alert">{$t(problem)}</div>{/if}
        <details>
          <summary>{$t('Example of a route description')}</summary>
          <strong>{$t('Remote access')}</strong>
          <div>{$t('Employees cannot connect to the company network from outside the office.')}</div>
          <div>{$t('Keywords')} · VPN, {$t('VPN tunnel')}</div>
          <div>{$t('Exclude from this route')} · {$t('Password resets')}</div>
        </details>
      </div>
    {/if}
  </div>
  {#if invalid && invalid!==current}
    <div role="alert"><button type="button" class="link" onclick={()=>select(invalid!)}>{$t('Check input')} · {invalid.name}</button> {$t(metadataProblem(invalid.metadata))}</div>
  {/if}
  {@render children()}
</section>

<style>
  #route-catalog { scroll-margin-top:135px; overflow-wrap:anywhere; container-type:inline-size }
  #route-catalog h2 { margin:0 }
  #route-catalog p { margin-top:10px }
  .coverage { color:var(--muted); font-variant-numeric:tabular-nums }
  .catalog { display:grid; grid-template-columns:minmax(190px,29%) minmax(0,1fr); gap:24px; align-items:start }
  .list,.editor { display:grid; min-width:0; gap:12px }
  .list { padding-right:16px; border-right:1px solid var(--line) }
  .choices { max-height:330px; overflow:auto; display:grid; gap:3px; padding:4px }
  .choice { background:var(--subtle);color:var(--ink); text-align:left;justify-content:space-between;padding:10px 12px;min-height:44px;min-width:0 }
  .choice:hover:enabled { color:var(--ink);background:var(--hover) }
  .choice[aria-pressed=true] { color:var(--accent-strong);background:var(--selected);box-shadow:inset 3px 0 var(--accent) }
  .choice small { display:block;color:var(--muted);font-weight:400 }
  .choice :global(svg) {flex:none}
  .terms { display:grid; grid-template-columns:repeat(2,minmax(0,1fr));gap:12px;align-items:end }
  .editor textarea { min-height:80px;resize:vertical;scroll-margin-top:135px }
  @media(max-width:480px){
    #route-catalog, #route-catalog input, #route-catalog textarea { scroll-margin-top:165px }
  }
  .editor small { color:var(--muted) }
  .counter { text-align:right;margin-top:-8px }
  [role=alert] { background:var(--danger-bg);color:var(--danger);padding:10px;font-size:13px }
  details {color:var(--muted);font-size:13px}
  summary {cursor:pointer;color:var(--ink);padding:6px 0}
  @container (max-width:670px) {
    .catalog { grid-template-columns:minmax(0,1fr);gap:14px }
    .list { border:0;padding:0 }
    .choices {max-height:160px}
  }
  @container (max-width:410px) { .terms {grid-template-columns:minmax(0,1fr)} }
</style>
