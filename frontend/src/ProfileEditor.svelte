<script lang="ts">
  import { t } from './i18n'
  import { Plus, Trash2, X, ArrowUp, ArrowRight } from '@lucide/svelte'
  import TrainingHistory from './TrainingHistory.svelte'
  import RouteCatalog from './RouteCatalog.svelte'
  import { metadataDraft, metadataProblem, type Draft } from './workspace'
  let { draft = $bindable(), admin }: { draft: Draft, admin:boolean } = $props()

  const steps=[
    {id:'profile-fields', title:'Jira fields'},
    {id:'profile-history', title:'Training history'},
    {id:'profile-routes', title:'Routes'},
    {id:'route-catalog', title:'Route descriptions'},
    {id:'profile-rules', title:'Rules'},
    {id:'profile-related', title:'Related issues'}
  ]
  const invalidDescription=$derived(draft.routes.some(r=>metadataProblem(r.metadata)))
  function jump(id:string) {
    const target=document.getElementById(id)
    target?.focus({preventScroll:true})
    target?.scrollIntoView({block:'start'})
  }

  const size=(value:string)=>new TextEncoder().encode(value).length
  const templateProblem=$derived(!draft.template.includes('{issues}') ? 'Include {issues} in the comment template.' :
    size(draft.template)>2000 ? 'Comment template exceeds 2000 bytes.' : '')
  let template=$state<HTMLTextAreaElement>()
  let search=$state<HTMLInputElement>()
  $effect(()=>{
    template?.setCustomValidity(templateProblem?$t(templateProblem):'')
    search?.setCustomValidity(size(draft.searchJql)>1024?$t('JQL exceeds 1024 bytes'):'')
  })

  function renameRoute(index: number, name: string) {
    const previous = draft.routes[index].name
    if (previous && draft.routes.filter(r => r.name === previous).length === 1) {
      for (const rule of draft.rules) if (rule.route === previous) rule.route = name
      for (const alias of draft.aliases) if (alias.route === previous) alias.route = name
    }
    draft.routes[index].name = name
  }
  function changeField(index: number) {
    draft.outputs.splice(index, 1)
    for (const route of draft.routes) route.values.splice(index, 1)
  }
  function addOutput() {
    draft.outputs.push('')
    for (const route of draft.routes) route.values.push({list:false, items:['']})
  }
  function removeRoute(i:number) {
    const [route] = draft.routes.splice(i,1)
    if (route.original) draft.policy.excluded.push(route.original)
  }
  function addRoute() {
    draft.routes.push({metadata:metadataDraft(),name:'',original:undefined, minimum:undefined, raised:undefined, values:draft.outputs.map(() => ({list:false,items:['']}))})
  }
</script>

{#snippet links(step:number)}
  <div class="step-links">
    <button class="link" type="button" onclick={()=>jump('profile-steps')}><ArrowUp size={14}/>{$t('All steps')}</button>
    {#if step<steps.length}
      <button class="link next" type="button" onclick={()=>jump(steps[step].id)}>{$t('Next · {step}',{step:$t(steps[step].title)})}<ArrowRight size={14}/></button>
    {/if}
  </div>
{/snippet}

<nav id="profile-steps" tabindex="-1" aria-label={$t('Profile setup')}>
  <p>{$t('Start with Jira fields, check the history and define routes. You can skip descriptions and rules, and keep the default search settings.')}</p>
  <div class="steps">
    {#each steps as step,i}
      <button type="button" aria-controls={step.id} onclick={()=>jump(step.id)}>
        <span class="step-number" aria-hidden="true">{i+1}</span>
        {$t(step.title)}
        {#if step.id==='route-catalog' && invalidDescription}<small>{$t('Check input')}</small>{/if}
      </button>
    {/each}
  </div>
</nav>

<section id="profile-fields" tabindex="-1">
  <h2><span class="step-number" aria-hidden="true">1</span>{$t("Jira fields")}</h2>
  <p>{$t('Choose the Jira issue type. The model reads inputs such as summary and description. Outputs such as components tell the team where to send the issue.')}</p>
  <p>{$t("Use Jira field IDs. Output fields define the class and cannot also be inputs.")}</p>
  <label>{$t("Issue type")}<input required bind:value={draft.type} /></label>
  <div class="columns">
    <div>
      <h4>{$t("Model inputs")}</h4>
      {#each draft.features as _,i}
        <div class="line">
          <input required aria-label={$t('Input field')+' ' + (i+1)} bind:value={draft.features[i]}/>
          <button type="button" class="icon" aria-label={$t('Remove input')+' ' + (i+1)} disabled={draft.features.length===1} onclick={() => draft.features.splice(i,1)}><X size={16}/></button>
        </div>
      {/each}
      <button type="button" class="link" onclick={() => draft.features.push('')}><Plus size={15}/>{$t("Add input")}</button>
    </div>
    <div>
      <h4>{$t("Output fields")}</h4>
      {#each draft.outputs as _,i}
        <div class="line">
          <input required aria-label={$t('Output field')+' ' + (i+1)} bind:value={draft.outputs[i]}/>
          <button type="button" class="icon" aria-label={$t('Remove output')+' ' + (i+1)} disabled={draft.outputs.length===1} onclick={() => changeField(i)}><X size={16}/></button>
        </div>
      {/each}
      <button type="button" class="link" onclick={addOutput}><Plus size={15}/>{$t("Add output")}</button>
    </div>
  </div>
  {@render links(1)}
</section>
<TrainingHistory {admin} bind:draft>{@render links(2)}</TrainingHistory>
<section id="profile-routes" tabindex="-1">
  <div class="row"><h2><span class="step-number" aria-hidden="true">3</span>{$t("Routes")}</h2><button type="button" class="link" onclick={addRoute}><Plus size={15}/>{$t("Add route")}</button></div>
  <p>{$t('Give each combination a unique route ID. For example, the vpn route can set components to Network. Select List if Jira expects an array, even for one value.')}</p>
  <p>{$t("Each route supplies one value or a list for every output field.")}</p>
  {#each draft.routes as route,i}
    <fieldset class="group flat">
      <legend>{$t("Route")} {i+1}</legend>
      <div class="line">
        <label>{$t("Route ID")}<input required value={route.name} oninput={e => renameRoute(i,e.currentTarget.value)}/></label>
        <button type="button" class="icon" disabled={draft.routes.length===1} aria-label={$t('Remove route')+' ' + (i+1)} onclick={() => removeRoute(i)}><Trash2 size={16}/></button>
      </div>
      <div class="columns values">
        {#each route.values as value,j}
          <div>
            <div class="row">
              <strong>{draft.outputs[j] || $t('Output')+' ' + (j+1)}</strong>
              <label class="inline"><input type="checkbox" disabled={value.items.length>1} bind:checked={value.list}/>{$t("List")}</label>
            </div>
            {#each value.items as _,k}
              <div class="line">
                <input required aria-label={draft.outputs[j]+' '+$t('value')+' '+(k+1)} bind:value={value.items[k]} />
                {#if value.items.length>1}
                  <button type="button" class="icon" aria-label={$t('Remove value')+' ' + (k+1)} onclick={() => value.items.splice(k,1)}><X size={16}/></button>
                {/if}
              </div>
            {/each}
            {#if value.list}<button type="button" class="link" onclick={() => value.items.push('')}><Plus size={14}/>{$t("Add value")}</button>{/if}
          </div>
        {/each}
      </div>
    </fieldset>
  {/each}
  {@render links(3)}
</section>
<RouteCatalog bind:draft>{@render links(4)}</RouteCatalog>
<section id="profile-rules" tabindex="-1">
  <div class="row"><h2><span class="step-number" aria-hidden="true">5</span>{$t("Rules")}</h2><button type="button" class="link" onclick={() => draft.rules.push({groups:[[{field:'',value:''}]],minimum:undefined,route:draft.routes[0].name})}><Plus size={15}/>{$t("Add rule")}</button></div>
  <p>{$t('Optional. Use a rule for a reliable signal, such as a vpn label in the labels field. Choose the route to suggest when the condition matches.')}</p>
  <p>{$t("Match all conditions in any one group. Conflicting routes require review.")}</p>
  {#each draft.rules as rule,i}
    <fieldset class="group flat">
      <legend>{$t("Rule")} {i+1}</legend>
      {#each rule.groups as group,g}
        <div class="condition-group">
          {#if g}<strong class="or">{$t("OR")}</strong>{/if}
          {#each group as condition,j}
            <div class="line">
              <label>{j ? $t('And field') : $t('If field')}<input required bind:value={condition.field}/></label>
              <label>{$t("Equals or includes")}<input required bind:value={condition.value}/></label>
              {#if group.length>1}
                <button type="button" class="icon" aria-label={$t('Remove condition')+' '+(j+1)} onclick={() => group.splice(j,1)}><X size={16}/></button>
              {/if}
            </div>
          {/each}
          <button type="button" class="link start" onclick={() => group.push({field:'',value:''})}><Plus size={15}/>{$t("Add condition")}</button>
          {#if rule.groups.length>1}
            <button type="button" class="link start" onclick={() => rule.groups.splice(g,1)}><Trash2 size={15}/>{$t("Remove group")}</button>
          {/if}
        </div>
      {/each}
      <button type="button" class="link start" onclick={() => rule.groups.push([{field:'',value:''}])}><Plus size={15}/>{$t("Add OR group")}</button>
      <div class="line decision-line">
        <label>{$t("Then suggest")}
          <select required bind:value={rule.route}>
            <option value="">{$t("Select a route")}</option>
            {#each draft.routes as route}<option value={route.name}>{route.name}</option>{/each}
          </select>
        </label>
        <label>{$t("Minimum model confidence")}
          <input type="number" min="0" max="1" step="any" placeholder={$t('Optional')} bind:value={rule.minimum} />
        </label>
        <button type="button" class="icon" aria-label={$t('Remove rule')+' '+(i+1)} onclick={() => draft.rules.splice(i,1)}><Trash2 size={16}/></button>
      </div>
      {#if rule.minimum != null}
        <p>{$t("The model must agree and meet the threshold. Models without confidence scores, including Qwen, require review.")}</p>
      {/if}
    </fieldset>
  {/each}
  {@render links(5)}
</section>

<section id="profile-related" tabindex="-1">
  <h2><span class="step-number" aria-hidden="true">6</span>{$t('Related issues')}</h2>
  <p>{$t('Choose past issues to show the operator. Leave the filter empty to search the full index. Raise the similarity threshold to show fewer, closer matches.')}</p>
  <label>{$t('Related issues JQL')}<input bind:this={search} maxlength="1024" placeholder="labels = priority" bind:value={draft.searchJql}/></label>
  {#if size(draft.searchJql)>1024}<small role="alert">{$t('JQL exceeds 1024 bytes')}</small>{/if}
  <button type="button" class="link" onclick={()=>draft.searchJql='(labels = priority OR created >= 2025-01-05)'}>{$t('Priority or since Jan 5, 2025')}</button>
  <p>{$t('Uses the same conditions as training JQL. Refresh the index after activation to see filtered results.')}</p>
  <div class="columns">
    <label>{$t('Maximum results')}<input type="number" min="1" max="50" required bind:value={draft.limit}/></label>
    <label>{$t('Project minimum similarity')}<input type="number" min="0" max={draft.raised??1} step="any" placeholder={$t('Automatic')} bind:value={draft.minimum}/></label>
  </div>
  <label>{$t('Raised minimum similarity')}<input type="number" min={draft.minimum??0.5} max="1" step="any" placeholder={$t('Automatic')} bind:value={draft.raised}/></label>
  <p>{$t('For low confidence, search across routes using the raised minimum. Defaults are 0.5 and 0.75. Empty route values inherit project settings.')}</p>
  <h4>{$t("Route thresholds")}</h4>
  <div class="columns overrides">
    {#each draft.routes as route}
      <label>{route.name} · {$t('Minimum similarity')}<input type="number" min="0" max={route.raised??draft.raised??1} step="any" placeholder={$t('Inherit')} bind:value={route.minimum}/></label>
      <label>{route.name} · {$t('Raised minimum similarity')}<input type="number" min={route.minimum??draft.minimum??0.5} max="1" step="any" placeholder={$t('Inherit')} bind:value={route.raised}/></label>
    {/each}
  </div>
  <label>{$t('Comment template')}<textarea bind:this={template} required rows="3" maxlength="2000" bind:value={draft.template}></textarea></label>
  {#if templateProblem}<small role="alert">{$t(templateProblem)}</small>
  {:else}<p>{$t('Include {issues} and optionally {route}. This preview is never posted.')}</p>{/if}
  <p>{$t('Review your changes and select Save profile at the top. Then open Models to train and compare candidates.')}</p>
  {@render links(6)}
</section>

<style>
  section, #profile-steps, section textarea { scroll-margin-top:135px }
  @media(max-width:480px){
    section, #profile-steps, section input, section select, section textarea { scroll-margin-top:165px }
  }
  #profile-steps { container-type:inline-size }
  #profile-steps p { font-size:13px; margin:0 0 12px }
  .steps { display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:6px }
  .steps button { justify-content:flex-start;background:var(--surface);color:var(--ink);border:1px solid var(--line);padding:8px 10px;text-align:left;overflow-wrap:anywhere }
  .steps button:hover:enabled { color:var(--accent-strong);background:var(--selected) }
  .steps small { color:var(--danger) }
  .step-links { display:flex;flex-wrap:wrap;justify-content:space-between;align-items:center;gap:8px;border-top:1px solid var(--line);padding-top:12px;margin-top:18px }
  .step-links .next { margin-left:auto;text-align:right }
  @container(max-width:650px){ .steps{grid-template-columns:repeat(2,minmax(0,1fr))} }
  @container(max-width:400px){ .steps{grid-template-columns:minmax(0,1fr)} }
  .condition-group { display:grid; gap:10px; min-width:0 }
  .or { display:flex; align-items:center; gap:12px; color:var(--accent); font-size:11px; letter-spacing:.08em }
  .or::after { content:""; height:1px; background:var(--line); flex:1 }

  section{container-type:inline-size}
  section .group.flat{background:transparent;border-radius:0;border:none;border-top:1px solid var(--line);margin:24px 0 0;padding:16px 0 0;gap:12px}
  section .group.flat legend{padding:0 12px 0 0;font-weight:650;font-size:13px;color:var(--ink)}
  section .line{align-items:flex-end}
  .row h2{margin:0}
  .row{margin-bottom:8px}
  .columns>div{min-width:0}
  .columns>div>.line+.line{margin-top:8px}
  .values .row strong{font:500 13px var(--mono);overflow-wrap:anywhere}
  .values .row .inline{cursor:pointer}
  .overrides{margin-bottom:20px}
  .group .decision-line{padding:14px 0 0;border-top:1px dashed var(--line)}
  .group .condition-group button{justify-self:start}
  section textarea{resize:vertical;font:13px/1.6 var(--mono);width:100%}
  @container(max-width:540px){
    section .columns{grid-template-columns:minmax(0,1fr)}
    .group.flat .line{flex-wrap:wrap}
    section .group.flat .line>label{flex:1 1 100%;min-width:0}
    section .line>input{min-width:0;flex:1}
    .group.flat .icon{margin-inline-start:auto}
  }
</style>
