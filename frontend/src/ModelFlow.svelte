<script lang="ts">
  import { tick } from 'svelte'
  import { ArrowRight, ChevronRight, Play, RefreshCw, Undo2 } from '@lucide/svelte'
  import { t } from './i18n'
  import Activation from './Activation.svelte'
  import { unavailable, type Project, type TrainingOptions } from './workspace'

  let { project, admin, canCheck, canConfigure, canTrain, busy, working, training = $bindable(),
    refresh, update, saveActivation, changeTab }:{
    project:Project, admin:boolean, canCheck:boolean, canConfigure:boolean, canTrain:boolean,
    busy:boolean, working:boolean, training:TrainingOptions, refresh:()=>void,
    update:(action:'train'|'activate'|'rollback',model?:string)=>void,
    saveActivation:(activation:Project['activation'])=>void, changeTab:(tab:string)=>void
  }=$props()

  const ready=$derived(project.qwen==='ready')
  const hybrid=$derived(training.mode==='hybrid')
  const requiresQwen=$derived(training.mode!=='basic')
  const invalidThreshold=$derived(hybrid && !(training.threshold!=null && training.threshold>0 && training.threshold<=100))
  const profile=$derived(project.profile)
  const descriptions=$derived(Object.values(profile.route_metadata??{}))
  const active=$derived(project.candidate ? project.active_report : project.models.find(m=>m.name===project.model))
  const modes=[
    {id:'basic',title:'Quick comparison',description:'Train word and character TF-IDF models on the CPU.'},
    {id:'hybrid',title:'Hybrid',description:'Try Word TF-IDF first. Ask Qwen only when the first model is unsure.'},
    {id:'qwen',title:'Full Qwen comparison',description:'Run Qwen on every validation issue and compare it with TF-IDF.'},
  ] as const
  const rows=$derived(project.models.map(model=>({
    model, current:!project.candidate && project.model===model.name, blocked:unavailable(project,model.name)
  })))
  const percent=(n:number|null|undefined)=>n==null ? $t('n/a') : (n*100).toFixed(1)+'%'
  const thresholdLabel=(n:number)=>Number((n*100).toPrecision(15))+'%'
  async function visit(tab:string,catalog=false) {
    changeTab(tab)
    await tick()
    if(catalog) document.getElementById('route-catalog')?.focus()
    else if(tab==='Check issue') document.querySelector<HTMLInputElement>('.issue-form input')?.focus()
    else document.querySelector('.page-intro')?.scrollIntoView()
  }
</script>

<section class="flow">
  <div class="summary row">
    <div><small>{$t('Active model')}</small>
      <strong>{project.model || $t('Rules only')}</strong>
      {#if active?.hybrid_threshold!=null}
        <small>{$t('Threshold')} {thresholdLabel(active.hybrid_threshold)}</small>
      {/if}
    </div>
    <div class="status">
      <span class={['badge',{review:!ready}]}>
        {ready ? $t('Qwen ready') : project.qwen==='offline' ? $t('Qwen offline') : $t('Qwen disabled')}
      </span>
      <button class="link" disabled={busy} onclick={refresh}><RefreshCw size={14}/>{$t('Refresh status')}</button>
    </div>
  </div>
  <div class="row catalog-info">
    <span id="model-catalog-coverage">{$t('Described routes')} {descriptions.filter(m=>m.description?.trim()).length} / {Object.keys(profile.routes).length}</span>
    {#if canConfigure}<button id="model-catalog-link" class="link" disabled={busy} onclick={()=>visit('Profile',true)}>{$t('Route descriptions')}<ChevronRight size={14}/></button>{/if}
  </div>
  {#if canTrain}
    <div class="step" id="model-prepare">
      <h2><span class="number">1</span>{$t('Review the training data')}</h2>
      <p>{$t('Use resolved issues with known routes. Check that the history includes at least two routes.')}</p>
      <dl>
        <div><dt>{$t('Source')}</dt><dd>{profile.connection ? project.connection_name : $t('Built-in Jira simulator')}</dd></div>
        <div><dt>{$t('Issue type')}</dt><dd>{profile.issue_type}</dd></div>
        <div><dt>{$t('Configured routes')}</dt><dd>{Object.keys(profile.routes).length}</dd></div>
      </dl>
      {#if profile.training_jql}<p>{$t('Training filter')} · <code>{profile.training_jql}</code></p>{/if}
      <div class="links">
        {#if canConfigure}<button class="link" disabled={busy} onclick={()=>visit('Profile')}>{$t('Review project settings')}<ChevronRight size={14}/></button>{/if}
        {#if admin}<button class="link" disabled={busy} onclick={()=>visit('Data quality')}>{$t('Review training labels')}<ChevronRight size={14}/></button>{/if}
      </div>
    </div>
    <form class="step" id="model-train" onsubmit={e=>{e.preventDefault();update('train')}}>
      <h2 id="mode-label"><span class="number">2</span>{$t('Choose a training run')}</h2>
      <fieldset aria-labelledby="mode-label" disabled={busy}>
        {#each modes as mode}
          <label class={['mode',{disabled:mode.id!=='basic' && !ready,selected:training.mode===mode.id}]}>
            <input id={'model-'+mode.id} type="radio" name="mode" value={mode.id} bind:group={training.mode} disabled={mode.id!=='basic' && !ready}/>
            <span><b>{$t(mode.title)}</b><small>{$t(mode.description)}</small></span>
          </label>
        {/each}
      </fieldset>
      {#if !ready}
        <p>{$t('Choose TF-IDF or wait for Qwen to be ready.')}</p>
      {/if}
      {#if requiresQwen && ready}
        {#if hybrid}
          <div class="threshold">
            <label>{$t('TF-IDF confidence threshold (%)')}
              <input id="hybrid-threshold" type="number" min="0" max="100" step="any" required
                disabled={busy} bind:value={training.threshold} aria-invalid={invalidThreshold} aria-describedby="threshold-help"/>
            </label>
            <p id="threshold-help">{$t('Below this score, or if TF-IDF cannot suggest a route, Qwen takes over. A higher threshold uses Qwen more often. Unresolved issues go to human review.')}</p>
          </div>
          {#if invalidThreshold}<p role="alert">{$t('Enter a threshold above 0 and up to 100%.')}</p>{/if}
          <p>{$t('This run evaluates the two stages together without changing Qwen weights. Activate the hybrid model manually.')}</p>
        {:else}
          <p>{$t('Training evaluates Qwen without changing its weights.')}</p>
        {/if}
        <details class="qwen-options">
          <summary>{$t('Advanced Qwen settings')}</summary>
          <label class="inline">
            <input type="checkbox" role="switch" disabled={busy} bind:checked={training.retrieve}/>
            {$t('Retrieve similar examples for Qwen')}
          </label>
          {#if training.retrieve}
            <label>{$t('Similar examples per request')}
              <select bind:value={training.neighbors} disabled={busy}>
                {#each [1,2,3,4,5,6,7,8] as n}<option value={n}>{n}</option>{/each}
              </select>
            </label>
            <p>{$t('Ariadne selects examples from the training split for each request. Retrieval skips LoRA and requires manual activation.')}</p>
          {:else}
            <label>{$t('Qwen example limit per route')}
              <select bind:value={training.limit} disabled={busy}>
                <option value={0}>{$t('Installation default')}</option>
                {#each [1,2,3,4,5,6,7,8] as n}<option value={n}>{n}</option>{/each}
              </select>
            </label>
            {#if training.limit}
              <p>{$t('Uses the earliest distinct training summaries per route. Capped runs skip LoRA and require manual activation.')}</p>
            {/if}
          {/if}
          {#if project.lora && !hybrid}
            <span class={['badge',{review:project.lora!=='ready'}]}>
              {project.lora==='ready' ? $t('LoRA ready') : project.lora==='offline' ? $t('LoRA offline') : $t('LoRA disabled')}
            </span>
            {#if project.lora==='ready' && !training.retrieve && !training.limit}
              {#if descriptions.length}<p class="review caution">{$t('The adapter must match the current route descriptions. Retrain an older adapter before enabling LoRA.')}</p>{/if}
              <label class="inline">
                <input type="checkbox" disabled={busy} bind:checked={training.lora}/>
                {$t('Include Qwen LoRA in comparison')}
              </label>
            {/if}
            <p>{$t('The comparison evaluates an adapter already fine-tuned locally. Use the CLI to fine-tune it.')}</p>
          {/if}
        </details>
      {/if}
      {#if project.candidate}<p class="review caution">{$t('A new run replaces the pending candidates.')}</p>{/if}
      <div class="start">
        <button type="submit" disabled={busy || (requiresQwen && !ready) || invalidThreshold}>
          <Play size={16}/>{working ? $t('Training on Jira history…') : $t('Train models')}
        </button>
        <p>{project.activation && admin && !hybrid && !(requiresQwen && (training.retrieve || training.limit))
            ? $t('Automatic activation is enabled for {model} if the quality checks pass.',{model:project.activation.model})
            : $t('Review the results before switching models.')}</p>
      </div>
    </form>
  {/if}

  <div class="step" id="model-compare" tabindex="-1">
    <h2>{#if canTrain}<span class="number">3</span>{/if}{$t('Compare validation results')}</h2>
    {#if project.models.length}
      <p>{$t('Accuracy measures correct routes. TF-IDF scores the top match before its review threshold. Coverage shows how often a model actually suggests a route.')}</p>
      {#if project.models[0].n!=null}<p>{$t('Validation issues')} · {project.models[0].n}</p>{/if}
      {#if project.candidate}<p class="review caution">{$t('The latest training run is awaiting approval. Routing stays unchanged until a candidate is activated.')}</p>{/if}
      <div class="scroll">
        <table>
          <thead><tr><th>{$t('Model')}</th><th>{$t('Accuracy')}</th><th>{$t('Coverage')}</th><th>Macro F1</th><th>Recall @ 3</th><th>{$t('Status')}</th></tr></thead>
          <tbody>
            {#each rows as {model:m,current,blocked}}
              <tr class={{ chosen:current }}>
                <th scope="row"><span>{m.name}</span>
                  {#if m.hybrid_threshold!=null}
                    <small>{$t('Threshold')} {thresholdLabel(m.hybrid_threshold)}</small>
                    {#if m.qwen_calls!=null && m.n!=null}<small>{$t('Qwen calls')} {m.qwen_calls} / {m.n}{#if m.n>0} ({percent(m.qwen_calls/m.n)}){/if}</small>{/if}
                  {/if}
                </th>
                {#each [m.accuracy,m.coverage,m.macro_f1,m.recall_at_3] as metric,i}
                  <td data-label={[$t('Accuracy'),$t('Coverage'),'Macro F1','Recall @ 3'][i]}>{percent(metric)}</td>
                {/each}
                <td>
                  {#if current}<span class={['badge',{review:blocked}]}>{$t(blocked?'Unavailable':'Active')}</span>
                  {:else if canTrain}<button class="link" disabled={busy || blocked} onclick={()=>update('activate',m.name)}>{$t('Activate')}<ChevronRight size={15}/></button>
                  {:else}{$t(blocked?'Unavailable':'Available')}{/if}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
      <details class="metric-guide">
        <summary>{$t('How to read the other scores')}</summary>
        <p>{$t('Macro F1 gives each route equal weight. Recall @ 3 checks for a known related issue in the top three results.')}</p>
      </details>
      {#if project.models.some(m=>unavailable(project,m.name))}<p>{$t('An unavailable model needs its local inference service before activation.')}</p>{/if}
    {:else}
      <p>{$t('No trained models for this profile yet.')}</p>
    {/if}
  </div>

  <div class="step" id="model-verify" tabindex="-1">
    <h2>{#if canTrain}<span class="number">4</span>{/if}{$t('Verify the active model')}</h2>
    <div class="model-state">
      <div>{$t('Active model')} <strong>{project.model || $t('Rules only')}</strong></div>
      {#if project.previous}
        <div class="previous">{$t('Previous model')} <strong>{project.previous}</strong>
          {#if canTrain}
            <button class="link" disabled={busy || unavailable(project,project.previous)} onclick={()=>update('rollback')}><Undo2 size={15}/>{$t('Roll back')}</button>
          {/if}
        </div>
      {/if}
    </div>
    {#if project.previous && unavailable(project,project.previous)}<p>{$t('Restore the previous inference service before rolling back.')}</p>{/if}
    {#if canCheck}
      <p>{$t('Test the saved profile without updating Jira.')}</p>
      <button class="link" disabled={busy} onclick={()=>visit('Check issue')}>{$t('Check issue')}<ArrowRight size={16}/></button>
    {:else}
      <p>{$t('Ask an operator to preview a known issue and verify its route.')}</p>
    {/if}
    {#key project.revision}
      <Activation {project} {admin} {busy} save={saveActivation}/>
    {/key}
  </div>
</section>

<style>
  .catalog-info { margin:12px 0; color:var(--muted); font-size:13px }
  .flow { --gutter:46px; overflow-wrap:anywhere; container-type:inline-size }
  .summary { border-bottom:1px solid var(--line); padding-bottom:18px }
  .summary strong { font-size:17px }
  .flow small { display:block; font-size:13px; font-weight:440; color:var(--muted); line-height:1.55 }
  .status,.links,.start { display:flex; flex-wrap:wrap; gap:4px 16px; align-items:center }
  .step { position:relative; margin-left:var(--gutter); padding:22px 0; scroll-margin-block:24px }
  .step:not(:last-child) { border-bottom:1px solid var(--line) }
  .step:last-child { padding-bottom:0 }
  .number { position:absolute; left:calc(-1 * var(--gutter)); display:grid; place-items:center;
    width:30px; height:30px; font-size:14px; border-radius:50%; color:var(--accent-strong); background:var(--selected) }
  .step:not(:last-child):has(.number)::before { position:absolute; content:""; border-left:1px solid var(--line);
    left:calc(15px - var(--gutter)); top:58px; bottom: -11px }
  .step:not(:has(.number)) { margin:0 }
  .flow .step p { margin:8px 0; line-height:1.55 }
  .flow dl { display:flex; gap:8px 36px; flex-wrap:wrap; margin:14px 0 6px }
  .flow dt { font-size:12px; color:var(--muted) }
  .flow dd { font-weight:580; font-size:14px; margin:3px 0 0 }
  .flow fieldset { display:grid; grid-template-columns:repeat(3,minmax(0,1fr)); gap:10px; margin-block:16px }
  .mode { display:flex; gap:10px; border:1px solid var(--line); border-radius:10px; padding:14px; cursor:pointer }
  .mode b { font-size:14px; font-weight:620; line-height:1.4 }
  .mode small { margin-top:5px }
  .mode.selected { border-color:var(--accent); background:var(--accent-wash) }
  .mode:not(.disabled):hover { border-color:var(--accent-edge) }
  .mode.disabled { color:var(--muted); background:var(--subtle); cursor:not-allowed }
  .mode input[type=radio] { flex:none; margin:2px 0 0; width:16px; height:16px; accent-color:var(--accent) }
  .threshold { display:flex; flex-wrap:wrap; align-items:center; gap:0 20px; margin-top:16px }
  .threshold label { max-width:18rem }
  .threshold p,.start p { flex:1 1 270px }
  .qwen-options { margin-block:10px; font-size:13px }
  .metric-guide { margin-top:8px; font-size:13px }
  .qwen-options summary,.metric-guide summary { font-weight:580; cursor:pointer; padding-block:10px }
  .qwen-options label { display:flex; gap:10px; align-items:center; flex-wrap:wrap; margin:12px 0 }
  .qwen-options select { margin:0; width:auto; max-width:100% }
  .qwen-options input { flex:none }
  .step .caution { padding:10px 12px; border-left:3px solid currentColor }
  .start { margin-top:16px }
  .flow .scroll { margin-top:16px; font-variant-numeric:tabular-nums }
  .flow th { white-space:normal }
  .flow tr td:last-child .link { margin-left:auto }
  .flow .step :global(.promotion) { margin:16px 0 0; padding:16px 0 0; border-bottom:none }
  @container(max-width:760px) {
    .flow fieldset { grid-template-columns:1fr }
    .mode { padding:12px }
    .mode small { margin-top:2px }
    .flow th,.flow td { padding:8px 6px }
  }
  @container(max-width:620px) {
    .step { margin-left:0 }
    .step:not(:last-child):has(.number)::before { display:none }
    .number { position:static; flex:none; width:26px; height:26px }
    .flow table,.flow tbody { display:block }
    .flow thead { clip-path:inset(50%); position:absolute; width:1px; height:1px; overflow:hidden }
    .flow tr { display:grid; gap:4px; padding:12px; border-top:1px solid var(--line); white-space:normal }
    .flow td,.flow th { border:none; padding:2px 0 }
    .flow td[data-label] { display:flex; justify-content:space-between; gap:10px }
    .flow td[data-label]::before { content:attr(data-label); color:var(--muted); font-size:13px }
    .flow .link { min-height:44px }
  }
</style>
