<script lang="ts">
  import SettingsYaml from './SettingsYaml.svelte'
  let editingYaml=$state(false)
  import { onMount } from 'svelte'
  import { CircleStop, History, RefreshCw, Route, Save, ScanSearch, ShieldCheck } from '@lucide/svelte'
  import { api, ApiError } from './workspace'
  import { t, language } from './i18n'

  let { project }:{project:string}=$props()
  type Policy={
    enabled:boolean, manual?:boolean, mode:'recommend'|'semi'|'auto'|'adaptive', fields:string[],
    transitions:Record<string,'dispatch'>, publish:boolean, fill_threshold:number, transition_threshold:number
  }
  type Outcome={
    issue:string, status:'planned'|'applied'|'skipped'|'review'|'pending', reason:string, route:string|null,
    confidence:number|null, fields:string[], transition:'dispatch'|null, commented:boolean, at:string|null
  }
  type Settings={
    revision:number, policy:Policy, global_enabled:boolean, shadow:boolean, can_dispatch:boolean,
    fields:string[], routes:string[], recent:Outcome[]
  }
  const url=$derived('projects/'+encodeURIComponent(project)+'/routing')
  let data=$state<Settings>()
  let draft=$state<Policy>()
  let routes=$state<string[]>([])
  let issue=$state('')
  let result=$state<Outcome>()
  let busy=$state(false)
  let error=$state('')
  let notice=$state('')
  const dispatch=$derived(draft?.mode==='auto'||draft?.mode==='adaptive')
  const complete=$derived(data?.can_dispatch && data.fields.every(id=>draft?.fields.includes(id)))
  const policy=$derived.by(():Policy|undefined=>{
    if (!draft) return
    const transitions:Policy['transitions']=dispatch
      ? Object.fromEntries(routes.map(route=>[route,'dispatch' as const])) : {}
    return {...draft,transitions,...(draft.mode==='recommend'?{fields:draft.manual?draft.fields:[],publish:false}:{})}
  })
  const dirty=$derived(JSON.stringify(policy)!==JSON.stringify(data?.policy))
  const invalid=$derived(policy?.enabled && policy.mode!=='recommend' && !policy.fields.length && !policy.publish
    ? 'Select fields or enable recommendations.'
    : (policy?.manual || (dispatch && routes.length)) && !complete ? 'Dispatch requires all routing fields and a complete mapping.'
    : policy?.mode==='adaptive' && !(policy.fill_threshold>=0 && policy.transition_threshold<=1 && policy.fill_threshold<=policy.transition_threshold)
    ? 'Use thresholds from 0 to 1. Dispatch must be at least as high as fill.' : '')

  function fromYaml(value:Policy){
    draft=value;routes=Object.keys(value.transitions);result=undefined;notice=error=''
  }
  function setData(value:Settings) {
    data=value
    draft=structuredClone(value.policy)
    routes=Object.keys(value.policy.transitions)
  }
  async function run(task:()=>Promise<void>) {
    if (busy) return
    busy=true
    error=notice=''
    result=undefined
    try { await task() }
    catch (e) {
      error=e instanceof ApiError && e.status===409 ? 'Settings changed. Refresh and try again.'
        : e instanceof Error ? e.message : 'Request failed.'
    } finally { busy=false }
  }
  function refresh() {
    if ((!dirty&&!editingYaml) || confirm($t('Discard routing changes?'))) void run(async()=>setData(await api<Settings>(url)))
  }
  function toggle() {
    const enabled=!data?.global_enabled
    if (enabled && !confirm($t('Allow writes for every project with an enabled policy?'))) return
    void run(async()=>{
      await api('routing/global',{enabled},'PUT')
      if (data) data.global_enabled=enabled
    })
  }
  function save() {
    if (invalid || !policy || !data) return
    if (policy.manual && !data.policy.manual && !confirm($t('Allow operators to dispatch issues in this simulator project?'))) return
    if (policy.enabled && policy.mode!=='recommend' && !confirm($t('Apply this routing policy to new issues in {project}?',{project}))) return
    void run(async()=>{
      setData(await api<Settings>(url,{revision:data?.revision,policy},'PUT'))
      notice='Routing saved.'
    })
  }
  function preview() {
    if (!invalid && issue.trim()) void run(async()=>{
      result=await api<Outcome>(url+'/preview',{issue:issue.trim(),policy})
    })
  }
  onMount(refresh)
</script>

{#snippet outcome(item:Outcome)}
  <div class="outcome">
    <div class="row"><strong>{item.issue}</strong><b class={{success:item.status==='applied'}}>{$t(item.status)}</b></div>
    {#if item.route}<div>{item.route}{item.confidence!=null?' · '+(100*item.confidence).toFixed(1)+'%':''}</div>{/if}
    <span>{$t(item.reason)}</span>
    {#if item.fields.length || item.transition || item.commented}
      <div class="details">{[...item.fields,item.transition,item.commented?$t('Comment'):''].filter(Boolean).join(' · ')}</div>
    {/if}
    {#if item.at}<time datetime={item.at}>{new Date(item.at).toLocaleString($language)}</time>{/if}
  </div>
{/snippet}

<div class="routing" aria-busy={busy}>
  <div class="row toolbar">
    <p>{$t('These controls affect the Jira simulator. Manual edits under Connections use separate permissions.')}</p>
    <button class="link" disabled={busy} onclick={refresh}><RefreshCw size={15}/>{$t('Refresh')}</button>
  </div>
  {#if error}<div class="flash mismatch" role="alert">{$t(error)}</div>{/if}
  {#if notice}<div class="flash" role="status">{$t(notice)}</div>{/if}
  {#if data && draft}
    <section class={['row master',{live:data.global_enabled}]}>
      <div>
        <h2><ShieldCheck/>{$t(data.global_enabled?'Global writes enabled':'Global writes stopped')}</h2>
        <p>{$t(data.shadow?'Shadow mode blocks writes even when enabled.':'This switch affects every project immediately.')}</p>
      </div>
      <button class={{link:!data.global_enabled}} disabled={busy} onclick={toggle}>
        {#if data.global_enabled}<CircleStop size={16}/>{/if}
        {$t(data.global_enabled?'Stop all writes':'Enable global writes')}
      </button>
    </section>
    <div class="grid">
      <section>
        <div class="row heading"><h2><span class="step-number" aria-hidden="true">1</span> <Route/>{project}</h2><small>v{data.revision}</small></div>
        <p class="step-hint">{$t("Start with recommendations. Manual dispatch is a separate permission. Preview the draft before saving this project.")}</p>
        <form id="routing-policy" data-settings-dirty={dirty||editingYaml} oninput={()=>{result=undefined;notice=''}} onsubmit={e=>{e.preventDefault();save()}}>
          <fieldset disabled={busy} oninput={()=>result=undefined} onchange={()=>result=undefined}>
            <label class="inline"><input type="checkbox" checked={draft.manual===true} onchange={e=>{if(draft)draft.manual=e.currentTarget.checked||undefined}}/>{$t('Allow manual dispatch')}</label>
            <small>{$t('Operators can submit a confirmed route from the duty desk. Select all routing fields. Global writes must be on and shadow mode off.')}</small>
            <label class="inline"><input type="checkbox" bind:checked={draft.enabled}/>{$t('Enable project routing')}</label>
            <label>{$t('Mode')}
              <select bind:value={draft.mode}>
                <option value="recommend">{$t('Recommend only')}</option>
                <option value="semi">{$t('Fill fields')}</option>
                <option value="auto">{$t('Fill and dispatch')}</option>
                <option value="adaptive">{$t('Adaptive')}</option>
              </select>
            </label>
            {#if draft.mode!=='recommend'||draft.manual}
              <fieldset>
                <legend>{$t('Fields to fill')}</legend>
                <div class="choices">
                  {#each data.fields as field}
                    <label class="inline"><input type="checkbox" value={field} bind:group={draft.fields}/>{field}</label>
                  {/each}
                </div>
              </fieldset>
            {/if}
            {#if draft.mode==='recommend'}
              <small>{$t('Automatic processing only previews the route.')}</small>
            {:else}
              {#if draft.mode==='adaptive'}
                <div class="thresholds">
                  <label>{$t('Fill threshold')}<input type="number" step="any" min="0" max="1" required bind:value={draft.fill_threshold}/></label>
                  <label>{$t('Dispatch threshold')}<input type="number" step="any" min="0" max="1" required bind:value={draft.transition_threshold}/></label>
                </div>
                <small>{$t('Without a confidence score, the issue stays unchanged.')}</small>
              {/if}
              {#if dispatch}
                <fieldset>
                  <legend>{$t('Dispatch these routes')}</legend>
                  <div class="choices">
                    {#each data.routes as route}
                      <label class="inline"><input type="checkbox" value={route} bind:group={routes} disabled={!complete&&!routes.includes(route)}/>{route}</label>
                    {/each}
                  </div>
                  {#if !complete && !routes.length}<small>{$t('Dispatch requires all routing fields and a complete mapping.')}</small>{/if}
                </fieldset>
              {/if}
              <label class="inline"><input type="checkbox" bind:checked={draft.publish}/>{$t('Publish recommendations')}</label>
            {/if}
            {#if invalid}<span class="warning" role="alert">{$t(invalid)}</span>{/if}
            {#if policy}<SettingsYaml {project} kind="routing" {busy} value={policy} apply={fromYaml} bind:dirty={editingYaml}/>{/if}
          </fieldset>
        </form>
      </section>
      <div class="stack">
        <section>
          <h2><span class="step-number" aria-hidden="true">2</span> <ScanSearch/>{$t('Test draft')}</h2>
          <p>{$t('Use an open, unassigned simulator issue at version 1. Preview respects global settings and makes no changes.')}</p>
          <form onsubmit={e=>{e.preventDefault();preview()}}>
            <fieldset disabled={busy}>
              <label>{$t('Issue key')}<input bind:value={issue} oninput={()=>result=undefined} required/></label>
              <button class="link" disabled={editingYaml||!!invalid||!issue.trim()}>{$t('Preview actions')}</button>
            </fieldset>
          </form>
          {#if result}<div role="status">{@render outcome(result)}</div>{/if}
        </section>
        <section class="apply">
          <h2><span class="step-number" aria-hidden="true">3</span> <Save/>{$t("Apply the policy")}</h2>
          <div class="row">
            <button type="submit" form="routing-policy" disabled={busy||!dirty||!!invalid||editingYaml}>{$t('Save routing')}</button>
            {#if dirty || editingYaml}<small>{$t('Unsaved changes')}</small>{/if}
          </div>
        </section>
        <section>
          <h2><span class="step-number" aria-hidden="true">4</span> <History/>{$t('Latest routing results')}</h2>
          <p class="step-hint">{$t("Check the outcome after processing an issue. Draft previews do not appear here.")}</p>
          <div class="history">
            {#each data.recent as item}
              {@render outcome(item)}
            {:else}
              <p>{$t('No routing results yet.')}</p>
            {/each}
          </div>
        </section>
      </div>
    </div>
  {:else if busy}<p role="status">{$t('Loading…')}</p>{/if}
</div>

<style>
  .routing { container-type:inline-size }
  .toolbar { gap:16px;margin:0 0 14px }
  .master { margin-bottom:18px; border-left:3px solid var(--green) }
  .master.live { border-left-color:var(--warning-edge); background:var(--warning-bg) }
  .routing .master p { margin-bottom:0 }
  .grid,.stack,.choices,.thresholds { display:grid; gap:18px; align-items:start }
  .grid { grid-template-columns:minmax(0,1.3fr) minmax(0,1fr) }
  .stack { grid-template-columns:minmax(0,1fr) }
  .thresholds { grid-template-columns:repeat(2,minmax(0,1fr)) }
  .choices { gap:8px; grid-template-columns:repeat(auto-fit,minmax(min(150px,100%),1fr)); max-height:260px; overflow:auto }
  .choices label { border:1px solid var(--line); padding:10px; border-radius:9px; font:500 13px var(--mono) }
  .choices label:has(:checked) { background:var(--selected); border-color:var(--accent-edge) }
  .inline { cursor:pointer }
  .inline input { flex:none }
  legend { padding:0; margin-bottom:8px; font-weight:620; font-size:13px }
  small,.outcome { font-size:13px; color:var(--muted) }
  .history { max-height:420px; overflow:auto; scrollbar-gutter:stable; padding-inline-end:14px }
  .history .outcome:first-child { margin-top:0 }
  .apply h2 { margin-bottom:16px }
  .outcome { display:grid; gap:5px; padding-top:14px; margin-top:14px; border-top:1px solid var(--line) }
  strong,.details { color:var(--ink); font:600 13px var(--mono) }
  .details,time { font-size:12px }
  .success { color:var(--green) }
  .warning { color:var(--danger) }
  @container(max-width:825px) { .grid { grid-template-columns:minmax(0,1fr) } }

  .toolbar p{flex:1 1 270px;margin:0;font-size:13px;color:var(--muted)}
  .master>div{flex:1 1 300px}
  .master h2{margin-bottom:6px}
  .master button.link{color:var(--accent-strong);border:1px solid var(--accent-edge);padding-inline:14px}
  .routing .grid>section,.stack{min-width:0}
  .heading{align-items:center;margin-bottom:8px}
  .heading h2{margin:0}
  form>fieldset{gap:16px}
  form>fieldset>button{justify-self:start}
  .stack fieldset{display:flex;flex-wrap:wrap;align-items:flex-end;gap:10px}
  .stack fieldset label{flex:1 1 160px}
  .stack fieldset button.link,.master button.link,.toolbar button.link{min-height:44px}
  .outcome{line-height:1.6;overflow-wrap:anywhere}
  .outcome b{font-size:12px}
  .outcome time{font-variant-numeric:tabular-nums}
  @container(max-width:430px){
    .thresholds{grid-template-columns:minmax(0,1fr)}
    .master button,form>fieldset>button,.apply button{width:100%}
  }

</style>
