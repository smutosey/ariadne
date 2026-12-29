<script lang="ts">
  import NewClasses from './NewClasses.svelte'
  import { t } from './i18n'
  import { api, metadataDraft, type Draft, type Fields } from './workspace'
  import { Plus, X } from '@lucide/svelte'
  import type { Snippet } from 'svelte'

  let {draft = $bindable(), admin, children}: {draft: Draft, admin:boolean, children:Snippet} = $props()
  type Preview={total:number,matched:number,classes:{outputs:Fields,count:number}[]}
  const params=$derived(JSON.stringify({project:draft.project,connection:draft.connection,issue_type:draft.type,features:draft.features,
    class_fields:draft.outputs,training_jql:draft.training_jql?.trim()??''}))
  let history=$state<Preview>()
  let filterInput=$state<HTMLInputElement>()
  const tooLong=$derived(new TextEncoder().encode(draft.training_jql??'').length>1024)
  $effect(()=>filterInput?.setCustomValidity(tooLong?$t('JQL exceeds 1024 bytes'):''))
  let last=$state('')
  let busy=$state(false)
  let error=$state('')
  function values(outputs:Fields){
    return draft.outputs.map(id=>({list:Array.isArray(outputs[id]),items:[outputs[id]].flat()}))
  }
  const known=$derived(new Set([
    ...draft.routes.map(r=>JSON.stringify(r.values)),
    ...draft.aliases.map(a=>JSON.stringify(values(a.outputs))),
    ...draft.policy.excluded.map(row=>JSON.stringify(values(row)))
  ]))
  const pending=$derived(history?.classes.filter(({outputs})=>!known.has(JSON.stringify(values(outputs)))) ?? [])
  function removeAlias(i:number){
    const [alias]=draft.aliases.splice(i,1)
    draft.policy.excluded.push(alias.outputs)
  }
  function add(outputs:Fields){
    const base=Object.values(outputs).flat().join('').toLowerCase().replace(/[^a-z0-9]/g,'') || 'route'
    let name=base
    for(let n=2;draft.routes.some(r=>r.name===name);n++) name=base+n
    draft.routes.push({metadata:metadataDraft(),name,original:undefined,minimum:undefined,raised:undefined,values:values(outputs)})
  }
  async function preview() {
    busy=true
    last=params
    history=undefined
    error=''
    try {history=await api<Preview>('setup/preview',JSON.parse(last))}
    catch(e){error=e instanceof Error?e.message:'Request failed.'}
    finally{busy=false}
  }
</script>

<section id="profile-history" tabindex="-1">
  <div class="row">
    <h2><span class="step-number" aria-hidden="true">2</span>{$t('Training history')}</h2>
    {#if admin}
      <button type="button" class="link" disabled={busy||tooLong} onclick={preview}>{$t('Preview history')}</button>
    {/if}
  </div>
  <p>{$t('Start with all resolved issues or narrow the sample with a Jira query (JQL). Each distinct combination of output values is a potential class.')}</p>
  {#if admin}<p>{$t('Preview history to check the counts. Add a class to create a route in step 3, or exclude a combination from discovery.')}</p>{/if}
  <label class="filter">{$t('Training JQL')}
    <input bind:this={filterInput} maxlength="1024" placeholder={$t('All resolved issues')} bind:value={draft.training_jql}/>
  </label>
  {#if tooLong}<small role="alert">{$t('JQL exceeds 1024 bytes')}</small>{/if}
  <p>{$t('Combine labels, created, project, issuetype and resolution with AND, OR and parentheses. AND takes priority.')}</p>
  {#if !admin}<p>{$t('Only an installation administrator can preview training history.')}</p>{/if}
  <NewClasses bind:policy={draft.policy}/>
  {#if params===last && history}
    <strong class="matched" role="status">{$t('{n} of {total} issues matched',{n:history.matched,total:history.total})}</strong>
    <h4>{$t('New combinations')} · {pending.length}</h4>
    {#each pending as group}
      <div class="row combination">
        <span>{draft.outputs.map(id=>[group.outputs[id]].flat().join(', ')).join(' / ')} · {$t('{n} examples',{n:group.count})}</span>
        <div>
          <button type="button" class="link" onclick={()=>add(group.outputs)}><Plus size={14}/>{$t('Add class')}</button>
          <button type="button" class="link" onclick={()=>draft.policy.excluded.push(group.outputs)}>{$t('Exclude')}</button>
        </div>
      </div>
    {/each}
  {:else if params===last && error}
    <p role="alert">{$t(error)}</p>
  {/if}
  {#if draft.policy.excluded.length}
    <h4>{$t('Excluded combinations')} · {draft.policy.excluded.length}</h4>
    <p>{$t('Removing a saved route or merge excludes its combination. Restore it to allow discovery again.')}</p>
    {#each draft.policy.excluded as row,i}
      <div class="row combination">
        <span>{Object.entries(row).map(([field,value])=>field+' = '+[value].flat().join(', ')).join(' / ')}</span>
        <button type="button" class="link" onclick={()=>draft.policy.excluded.splice(i,1)}>{$t('Restore combination')}</button>
      </div>
    {/each}
  {/if}
  {#each draft.aliases as alias,i}
    <div class="line">
      <label>{Object.values(alias.outputs).flat().join(' / ')} · {$t('Merge into')}
        <select required bind:value={alias.route}>
          <option value="">{$t('Select a route')}</option>
          {#each draft.routes as route}<option value={route.name}>{route.name}</option>{/each}
        </select>
      </label>
      <button type="button" class="icon" aria-label={$t('Remove merge')+' '+(i+1)} onclick={()=>removeAlias(i)}><X size={15}/></button>
    </div>
  {/each}
  {@render children()}
</section>

<style>
  .combination { border-bottom:1px solid var(--line); padding:8px 0; font-size:13px; overflow-wrap:anywhere }
  .combination div { display:flex; flex-wrap:wrap; gap:12px }

  section{container-type:inline-size;scroll-margin-top:135px}
  @media(max-width:480px){
    section, section :global(input), section :global(select) { scroll-margin-top:165px }
  }
  .row h2{margin-bottom:0}
  .row:first-child{margin-bottom:16px}
  .filter input{font:13px/1.6 var(--mono)}
  .matched{display:block;color:var(--green);font-size:14px;padding-top:18px;border-top:1px solid var(--line)}
  .combination span{flex:1 1 210px;line-height:1.55}
  section h4{margin-top:18px}
  .line{padding-top:12px}
  .line label{min-width:0}
  @container(max-width:520px){
    .combination span{flex-basis:100%}
    .combination div{justify-content:flex-start}
  }
</style>
