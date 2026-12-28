<script lang="ts">
  import { onMount } from 'svelte'
  import { ArrowLeft, ArrowRight, Check, GitFork, ListFilter, Plus, SlidersHorizontal, X } from '@lucide/svelte'
  import { t } from './i18n'
  import NewClasses from './NewClasses.svelte'
  import { api, defaultPolicy, type Fields, type Profile } from './workspace'

  type Catalog = {
    remote?:boolean, key: string, name: string, issue_types: string[], features: string[],
    fields: { id: string, name: string, multiple: boolean, options: string[] }[],
    combinations: Fields[]
  }
  type Preview = { total: number, matched: number, classes: {outputs: Fields, count: number}[], sample: string[] }
  type Row = { outputs: Fields, count: number, name: string, target: number | 'own' | 'exclude' }
  let { configured, oncreated, oncancel }: {
    configured: string[], oncreated: (key:string)=>void, oncancel: ()=>void
  } = $props()

  type Site={id:string,rev:number,config:{name:string,url:string,credential:string}}
  let sites=$state<Site[]>([])
  let connection=$state('')
  const site=$derived(sites.find(s=>s.id===connection))
  const remote=$derived(!!site&&site.config.credential!=='fixture')
  let edited=$state(false)
  let yaml=$state(''),yamlMode=$state(false)
  let policy = $state(defaultPolicy())
  let catalog = $state<Catalog[]>([])
  let project = $state('')
  let issueType = $state('')
  let features = $state<string[]>([])
  let fields = $state<string[]>([])
  let filter = $state('')
  let preview = $state<Preview>()
  let rows = $state<Row[]>([])
  let originalMapping = $state('')
  function backToFields(){
    if(JSON.stringify(rows)!==originalMapping&&!confirm($t('Discard class mapping edits and return to fields?')))return
    rows=[];preview=undefined;addition=error=''
  }
  function changeSourceProject(el:HTMLSelectElement){
    if(busy||el.value===project)return
    if(edited&&!confirm($t('Discard the setup draft and switch projects?'))){el.value=project;return}
    const next=el.value
    void run(async()=>{
      try{await pick(next);edited=false}
      catch(e){el.value=project;throw e}
    })
  }
  let addition = $state('')
  let busy = $state(true)
  let error = $state('')
  const available = $derived(catalog.filter(p => !configured.includes(p.key)))
  const selected = $derived(available.find(p => p.key === project))
  const steps = $derived([$t('Source and fields'), $t('Class mapping')])
  const templates = $derived([
    { name:$t('All resolved issues'), value:'' },
    { name:$t('Priority or since Jan 5, 2025'), value:'(labels = priority OR created >= 2025-01-05)' },
    { name:$t('Priority only'), value:'labels = priority' },
    { name:$t('Exclude priority'), value:'labels != priority' },
    { name:$t('From a date'), value:'created >= 2025-01-05' }
  ])

  const label = (output:Fields) => fields.map(id => [output[id]].flat().join(', ')).join('  /  ')
  const signature = (output:Fields) => JSON.stringify(fields.map(id => output[id]))
  const primary = $derived(rows.map((row,index) => ({row,index})).filter(({row}) => row.target === 'own'))
  const names = $derived(primary.map(({row}) => row.name.trim()))
  const remaining = $derived.by(() => {
    const seen = new Set(rows.map(row => signature(row.outputs)))
    const options: Fields[] = []
    for (const combo of selected?.combinations ?? []) {
      const key = signature(combo)
      if (!seen.has(key)) {
        seen.add(key)
        options.push(Object.fromEntries(fields.map(id => [id,combo[id]])))
      }
    }
    return options
  })
  const invalid = $derived(!names.length ? $t('Keep at least one class.') :
    names.some(name => !/^[a-zA-Z0-9]+$/.test(name) || name === 'REVIEW') || new Set(names).size !== names.length ? $t('Use unique IDs with Latin letters and digits. REVIEW is reserved.') : '')

  function select(key:string) {
    preview=undefined;rows=[];addition=''
    policy = defaultPolicy()
    project = key
    const source = available.find(p => p.key === key)
    issueType = source?.issue_types[0] ?? ''
    features = source?.features.filter(id => id === 'summary' || id === 'description') ?? []
    if (!features.length && source) features = source.features.slice(0,1)
    fields = source?.fields.filter(f=>!source.remote||f.id==='components').map(f => f.id) ?? []
    filter = error = ''
  }
  async function run(task:()=>Promise<void>) {
    error = ''
    busy = true
    try { await task() }
    catch (e) { error = e instanceof Error ? e.message : 'Request failed.' }
    finally { busy = false }
  }
  function source(){
    return {connection:connection||undefined,connection_revision:site?.rev}
  }
  async function pick(key:string){
    if(remote){
      const [detail]=await api<Catalog[]>('setup/catalog',{...source(),project:key})
      catalog=catalog.map(item=>item.key===key?detail:item)
    }
    select(key)
  }
  function load(next=connection) {
    return run(async () => {
      catalog=[];project='';preview=undefined;rows=[];addition='';yaml='';yamlMode=false
      const list=await api<{items:Site[]}>('connections')
      sites=list.items
      connection=next
      if(connection&&(!site||!site.config.credential))throw Error('Connection not found')
      catalog=connection?await api<Catalog[]>('setup/catalog',source()):await api<Catalog[]>('setup/catalog')
      if (!remote&&available.length) await pick(available[0].key)
      edited=false
    })
  }
  function switchSite(el:HTMLSelectElement){
    if(busy)return
    if(edited&&!confirm($t('Discard the setup draft and switch connections?'))){el.value=connection;return}
    void load(el.value)
  }
  onMount(() => { void load() })

  function settings() {
    return {
      connection:connection||undefined,project, issue_type:issueType, training_jql:filter.trim(),
      features:selected!.features.filter(id => features.includes(id)),
      class_fields:selected!.fields.map(f => f.id).filter(id => fields.includes(id))
    }
  }
  function add(outputs:Fields, count=0) {
    const base = label(outputs).toLowerCase().replace(/[^a-z0-9]+/g,'') || 'route'
    let name = base
    for (let n=2; rows.some(row => row.name === name); n++) name = base + n
    rows.push({outputs, count, name, target:'own'})
    addition = ''
  }
  function discover() {
    return run(async () => {
      const request = settings()
      const result = await api<Preview>('setup/preview',{...request,...source()})
      fields = request.class_fields
      rows = []
      addition = ''
      for (const group of result.classes) add(group.outputs,group.count)
      originalMapping=JSON.stringify(rows)
      preview = result
    })
  }
  function profileDraft(){
    const routes = Object.fromEntries(primary.map(({row}) => [row.name.trim(),row.outputs]))
    const aliases = rows.flatMap(row => typeof row.target === 'number' ?
      [{outputs:row.outputs, route:rows[row.target].name.trim()}] : [])
    const excluded = rows.filter(row => row.target==='exclude').map(row => row.outputs)
    return {...settings(),routes,aliases,new_classes:{...policy,excluded},rules:[],write_enabled:false}
  }
  function showYaml(){
    void run(async()=>{
      yaml=preview?(await api<{yaml:string}>('setup/yaml',{profile:profileDraft()})).yaml:''
      yamlMode=true
    })
  }
  function create() {
    if (busy || (!yamlMode&&(invalid || !preview))) return
    return run(async () => {
      const profile=yamlMode?(await api<{profile:Profile}>('setup/yaml',{yaml})).profile:profileDraft()
      if((profile.connection??'')!==connection)throw Error('The YAML connection must match the selected Jira connection.')
      if(!available.some(p=>p.key===profile.project))throw Error('Choose an available project key.')
      const result = await api<{project:string}>('projects',{profile,connection_revision:site?.rev})
      edited=false
      oncreated(result.project)
    })
  }
</script>

<section class="setup project-setup" data-unsaved={edited} oninput={e=>{if(!(e.target as Element).matches('[data-source]'))edited=true}}>
  <div class="row heading">
    <h2><GitFork/>{$t('New project')}</h2>
    <button class="link" disabled={busy} onclick={()=>oncancel()}><X size={15}/>{$t('Cancel')}</button>
  </div>
  <div class="source">
  <label>{$t('Jira connection')}
    <select data-source value={connection} onchange={e=>switchSite(e.currentTarget)} disabled={busy}>
      <option value="">{$t('Built-in Jira simulator')}</option>
      {#each sites as item}
        <option value={item.id} disabled={!item.config.credential}>{item.config.name} · {item.config.url}{!item.config.credential?' · '+$t('Draft'):''}</option>
      {/each}
    </select>
  </label>
  <p>{$t('This connection supplies the project catalog, issue history and new issues. It cannot be changed after creation.')}</p>
  {#if remote}<p>{$t('External projects use read-only access. Simulator routing and audience-based recommendations are unavailable.')}</p>{/if}
  {#if site}<details><summary>{$t('Connection ID')}</summary><code>{site.id}</code></details>{/if}
  </div>
  {#if remote&&!preview&&!yamlMode&&available.length}
    <label>{$t('Jira project')}
      <select value={project} disabled={busy} data-source onchange={e=>changeSourceProject(e.currentTarget)}>
        <option value="" disabled>{$t('Select a Jira project')}</option>
        {#each available as source}<option value={source.key}>{source.key} · {source.name}</option>{/each}
      </select>
    </label>
  {/if}
  {#if yamlMode}
    <label>{$t('New project YAML')}<textarea rows="16" spellcheck="false" bind:value={yaml}></textarea></label>
    <p>{$t('Use the selected connection ID in connection. Omit it for the built-in simulator. Creating the project uses the YAML below.')}</p>
    <div class="row actions">
      <button class="link" disabled={busy} onclick={()=>{if(!yaml.trim()||confirm($t('Discard your YAML edits?'))){yamlMode=false;yaml=''}}}>{$t('Back to form')}</button>
      <button disabled={busy||!yaml.trim()} onclick={create}>{$t('Create project')}</button>
    </div>
  {:else if !selected}
    {#if busy}
      <p role="status">{$t('Loading projects…')}</p>
    {:else if remote&&available.length}
      <p>{$t('Choose a project to load its issue types and available fields.')}</p>
    {:else if error}
      <button class="link" onclick={()=>load()}>{$t('Retry')}</button>
    {:else}
      <p>{$t('No new projects are available. Each project key can be used once across this installation.')}</p>
    {/if}
  {:else}
    <div class="steps">
    <button type="button" class="link" disabled={busy||!!(preview&&invalid)} onclick={showYaml}>{$t(preview?'Edit project as YAML':'Create from YAML')}</button>
    <ol>
      {#each steps as step,i}
        <li aria-current={i===Number(!!preview)?'step':undefined}>
          <span>{#if preview && !i}<Check size={14}/>{:else}{i+1}{/if}</span>{step}
        </li>
      {/each}
    </ol>
    </div>
    {#if !preview}
      <form onsubmit={e=>{ e.preventDefault(); void discover() }}>
        <fieldset disabled={busy}>
          <div class="columns">
            {#if !remote}<label>{$t('Jira project')}
              <select value={project} data-source onchange={e=>changeSourceProject(e.currentTarget)}>
                {#each available as source}<option value={source.key}>{source.key} · {source.name}</option>{/each}
              </select>
            </label>{/if}
            <label>{$t('Issue type')}
              <select bind:value={issueType}>{#each selected.issue_types as type}<option>{type}</option>{/each}</select>
            </label>
          </div>
          <div>
            <h4><SlidersHorizontal size={16}/>{$t('Input fields')}</h4>
            <div class="choices" role="group" aria-label={$t('Input fields')}>
              {#each selected.features as feature}
                <label><input type="checkbox" value={feature} bind:group={features}/>{feature}</label>
              {/each}
            </div>
          </div>
          <div>
            <h4><GitFork size={16}/>{$t('Class fields')}</h4>
            <p>{$t('Each distinct combination defines a suggested route.')}</p>
            <div class="choices field-list" role="group" aria-label={$t('Class fields')}>
              {#each selected.fields as field}
                <label>
                  <input type="checkbox" value={field.id} bind:group={fields}/>
                  <span>{field.name}<small>{field.id}</small></span>
                </label>
              {/each}
            </div>
          </div>
          <div>
            <h4><ListFilter size={16}/>{$t('Training history')}</h4>
            <p>{$t('Only resolved issues of the selected project and issue type are included.')}</p>
            <div class="presets">
              {#each templates as preset}
                <button type="button" aria-pressed={filter===preset.value} onclick={()=>{if(filter!==preset.value)edited=true;filter=preset.value}}>{preset.name}</button>
              {/each}
            </div>
            <label>{$t('Training JQL')}
              <input class="query" placeholder="labels = priority AND created >= 2025-01-05" bind:value={filter}/>
            </label>
            <small>{$t('Combine labels, created, project, issuetype and resolution with AND, OR and parentheses. AND takes priority.')}</small>
          </div>
          <div class="row actions">
            <span>{#if !fields.length || !features.length}{$t('Choose at least one input and one class field.')}{/if}</span>
            <button disabled={!fields.length || !features.length || !issueType}>{busy?$t('Loading…'):$t('Preview history')}<ArrowRight size={16}/></button>
          </div>
        </fieldset>
      </form>
    {:else}
      <form onsubmit={e=>{ e.preventDefault(); void create() }}>
        <fieldset disabled={busy}>
          <div class="summary">
            <div class="row"><strong>{project} · {issueType}</strong><b>{$t('{n} of {total} issues matched',{n:preview.matched,total:preview.total})}</b></div>
            {#if filter.trim()}<code>{filter.trim()}</code>{/if}
            {#if preview.sample.length}<small>{$t('Sample issue keys')} · {preview.sample.join(' · ')}</small>{/if}
          </div>
          <div>
            <h4>{$t('Class mapping')} · {primary.length}</h4>
            <p>{$t('Rename, exclude or merge classes. Merged examples train the target route and use its output values. Use Latin letters and digits for route IDs.')}</p>
            {#if !preview.matched}
              <p>{$t('No matching history. Adjust the filter or add classes manually.')}</p>
            {/if}
            <small>{fields.map(id => selected?.fields.find(f=>f.id===id)?.name ?? id).join(' / ')}</small>
            {#each rows as row,i}
              <div class={['mapping',{excluded:row.target==='exclude'}]}>
                <div>
                  <strong>{label(row.outputs)}</strong>
                  <small>{row.count ? $t('{n} examples',{n:row.count}) : $t('Manual class')}</small>
                </div>
                <select aria-label={$t('Action')+' '+(i+1)} disabled={rows.some(other=>other.target===i)} bind:value={row.target}>
                  <option value="own">{$t('Keep class')}</option>
                  <option value="exclude">{$t('Exclude')}</option>
                  {#each primary as choice}
                    {#if choice.index!==i}
                      <option value={choice.index}>{$t('Merge into')} · {choice.row.name}</option>
                    {/if}
                  {/each}
                </select>
                {#if row.target==='own'}
                  <input aria-label={$t('Route ID')+' '+(i+1)} required bind:value={row.name}/>
                {:else if row.target==='exclude'}
                  <small>{$t('Excluded from training')}</small>
                {:else}
                  <small>→ {label(rows[row.target].outputs)}</small>
                {/if}
              </div>
            {/each}
            {#if remaining.length}
              <div class="line manual">
                <label>{$t('Additional combination')}
                  <select bind:value={addition}>
                    <option value="">{$t('Select field values')}</option>
                    {#each remaining as choice}<option value={signature(choice)}>{label(choice)}</option>{/each}
                  </select>
                </label>
                <button class="link" type="button" disabled={!addition} onclick={()=>{add(remaining.find(o=>signature(o)===addition)!);edited=true}}><Plus size={16}/>{$t('Add class')}</button>
              </div>
            {/if}
          </div>
          <NewClasses bind:policy/>
          <small>{invalid || $t('Jira writes stay disabled. Set rules in Profile and train a model in Models.')}</small>
          <div class="row actions">
            <button type="button" class="link" onclick={backToFields}><ArrowLeft size={16}/>{$t('Back to fields')}</button>
            <button disabled={!!invalid}>{busy?$t('Saving…'):$t('Create project')}<Check size={16}/></button>
          </div>
        </fieldset>
      </form>
    {/if}
  {/if}
  {#if error}<p role="alert">{$t(error)}</p>{/if}
</section>

<style>
  .setup textarea{width:100%;font-family:monospace}
  .setup>label{display:block;margin:12px 0;overflow-wrap:anywhere}
  .setup { margin-top:0; container-type:inline-size; overflow-wrap:anywhere }
  ol { padding:0; display:grid; grid-template-columns:repeat(2,minmax(0,1fr)); margin:0 0 24px; list-style:none }
  .setup ol li { border-top:0; border-bottom:2px solid var(--line); display:flex; align-items:center; gap:9px; font-size:13px; font-weight:600; color:var(--muted); padding:0 6px 12px 0 }
  li span { display:grid; place-items:center; flex:none; width:24px; height:24px; border-radius:50%; background:var(--paper) }
  .setup ol li[aria-current] { border-color:var(--accent); color:var(--accent) }
  li[aria-current] span { background:var(--accent); color:var(--on-accent) }
  h4 { margin:5px 0 8px }
  .choices,.presets { display:flex; flex-wrap:wrap; gap:8px }
  .choices label,.presets button { border:1px solid var(--line); background:var(--surface); display:flex; gap:9px; align-items:center; padding:9px 13px; border-radius:8px; cursor:pointer; color:var(--ink) }
  .choices label:has(:checked),.presets button[aria-pressed=true],.presets button:hover:enabled { background:var(--accent-wash); border-color:var(--accent-edge); color:var(--accent-strong) }
  .presets { margin-bottom:13px }
  .presets button { min-height:34px; font-size:12px; padding:6px 11px }
  .query { font:13px/1.6 var(--mono) }
  small,.actions span { display:block; font-size:12px; color:var(--muted); font-weight:460 }
  label + small,.summary small,.summary code,.summary + div>small { display:block; margin-top:7px }
  .actions { padding-top:16px; border-top:1px solid var(--line) }
  .summary { border-left:3px solid var(--green); padding:12px 16px; background:var(--success-bg); border-radius:0 8px 8px 0 }
  .summary b { font-size:13px; color:var(--green) }
  .mapping { display:grid; grid-template-columns:minmax(0,1.3fr) repeat(2,minmax(0,1fr)); gap:14px; align-items:center; padding:12px 0; border-bottom:1px solid var(--line) }
  .mapping input,.mapping select { margin:0 }
  .mapping strong { font-size:13px }
  .mapping.excluded strong { text-decoration:line-through; color:var(--muted) }
  .manual { margin-top:16px }
  .manual button { min-height:44px }
  [role=alert] { color:var(--danger) }
  @container (max-width:560px) {
    .mapping { grid-template-columns:minmax(0,1fr); gap:8px }
    .manual { flex-direction:column; align-items:stretch }
    li { font-size:12px }
  }

  .source{margin:16px 0 22px;display:grid;gap:8px}
  .setup .source p,.setup .source details{margin:0;color:var(--muted);font-size:13px}
  summary{cursor:pointer;width:fit-content}
  details code{display:block;user-select:all;overflow-wrap:anywhere;margin-top:8px}
  .steps{display:flex;align-items:start;gap:16px;margin:20px 0}
  .steps ol{order:-1;flex:1;margin:0}
  .setup fieldset>div:has(>h4){padding-top:18px;border-top:1px solid var(--line)}
  .field-list{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(195px,100%),1fr));max-height:300px;overflow:auto}
  .field-list label{min-width:0}
  .choices label:focus-within{outline:2px solid var(--ink);outline-offset:-2px}
  .choices input{flex:none}
  .presets button{white-space:normal;text-align:start}
  .actions{gap:12px;flex-wrap:wrap}
  @container(max-width:680px){
    .steps{display:grid;gap:8px}
    .steps ol{order:0}
    .steps button{justify-self:end}
    .setup .actions button:not(.link){width:100%}
  }

</style>
