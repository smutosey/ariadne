<script lang="ts">
  import { onMount } from 'svelte'
  import { ArrowLeft, ArrowRight, Check, ShieldAlert } from '@lucide/svelte'
  import { t } from './i18n'
  import { api, ApiError, type Fields } from './workspace'

  let { path, routes }:{path:string; routes:Record<string,Fields>}=$props()
  const reasons={semantic:'Semantic match across routes',duplicate:'Duplicate text',conflict:'Same text, different routes',similar:'Similar text, different routes',ambiguous:'Ambiguous wording'}
  const states={approve:'Approved',correct:'Corrected',quarantine:'Quarantined'}
  type Peer={issue:string; summary:string; description:string; route:string}
  type Row=Peer & {original:string; split:'train'|'validation'; action:keyof typeof states|null; reason:keyof typeof reasons|null; peer:Peer|null; score:number|null}
  type Policy={lexical:number,semantic:number,auto_scan:boolean}
  type Report={qwen_available:boolean;policy:Policy;semantic_available:boolean;snapshot:string;dataset_id:string;version:number;total:number;flagged:number;reviewed:number;quarantined:number;matched:number;limit:number;rows:Row[];comparison:null|{model:string;before:number;after:number;n:number}}
  const comparisons={same:'Same',different:'Different',unclear:'Unclear'}
  const verdicts={same_intent:'Same intent',different_intent:'Different intents',unclear:'Unclear'}
  const explanations={order_disagreement:'The comparison changed when the requests were reversed.',context_limit:'This pair exceeds the local model input limit.',same_request:'Both requests ask for the same action on the same object.',different_action:'The requested actions differ.',different_object:'The requests concern different objects.',insufficient_context:'More context is needed.'}
  type Analysis={issue:string;peer:string;action:keyof typeof comparisons;object:keyof typeof comparisons;verdict:keyof typeof verdicts;reason:keyof typeof explanations}

  let data=$state<Report>()
  let policy=$state<Policy>({lexical:.8,semantic:.94,auto_scan:false})
  let checked=$state<string[]>([])
  let bulkRoute=$state('')
  let decision=$state('')
  const train=$derived(data?.rows.filter(r=>r.split==='train')??[])
  const batchRoutes=$derived(Object.keys(routes).filter(id=>!train.some(r=>checked.includes(r.issue) && (id===r.original || id===r.route))))
  let selected=$state('')
  let route=$state('')
  let busy=$state(false)
  let error=$state('')
  let message=$state('')
  let filter=$state('flagged')
  let semantic=$state(false)
  let search=$state('')
  let query=$state('')
  let offset=$state(0)
  const current=$derived(data?.rows.find(r=>r.issue===selected))
  const c=$derived(data?.comparison)
  const peer=$derived(current?.peer)
  let analyzing=$state(false)
  let results=$state(new Map<string,Analysis>())
  const result=$derived(results.get(selected))
  const candidates=$derived(data?.rows.filter(r=>r.peer).sort((a,b)=>priority(b)-priority(a)).slice(0,40)??[])
  const queue=$derived([...(data?.rows??[])].sort((a,b)=>Number(conflict(b))-Number(conflict(a))))
  const endpoint=$derived(path+'/labels')
  const percent=(n:number)=>(n*100).toFixed(1)+'%'

  function priority(row:Row){
    return 2*Number(row.route!==row.peer?.route)+Number(row.split==='train')
  }
  function conflict(row:Row){
    return row.route!==row.peer?.route && results.get(row.issue)?.verdict==='same_intent'
  }
  function analyze(rows:Row[]){
    if(!data?.qwen_available||!rows.length)return
    const snapshot=data.snapshot
    void run(async()=>{
      analyzing=true
      try{
        const reply=await api<{snapshot:string;results:Analysis[]}>(endpoint+'/analyze',{snapshot,semantic,issues:rows.map(r=>r.issue)})
        if(snapshot!==data?.snapshot||reply.snapshot!==snapshot||rows.some(r=>!reply.results.some(a=>a.issue===r.issue&&a.peer===r.peer?.issue))){
          results=new Map()
          error='Data changed. Refresh before editing.'
          return
        }
        results=new Map([...results,...reply.results.map(a=>[a.issue,a] as const)])
        if(rows.length>1)select(queue[0].issue)
      }catch(e){
        if(e instanceof ApiError&&e.status===409)throw e
        results=new Map()
        error='Qwen review failed. You can still review labels manually.'
      }finally{analyzing=false}
    })
  }
  function mapping(id:string){
    return [id,...Object.entries(routes[id]??{}).map(([field,v])=>field+' = '+(Array.isArray(v)?v.join(', '):v))].join(' · ')
  }

  function select(id:string){
    selected=id
    route=''
    message=''
  }
  async function load(start=0, keep=''):Promise<void>{
    const params=new URLSearchParams({filter,offset:String(start),q:query,semantic:String(semantic)})
    const report=await api<Report>(endpoint+'?'+params)
    if(start>0 && start>=report.matched) return load(0,keep)
    checked=[]
    results=new Map()
    decision=bulkRoute=''
    data=report
    policy={...report.policy}
    offset=start
    select(report.rows.find(r=>r.issue===keep)?.issue ?? report.rows[0]?.issue ?? '')
  }
  async function run(task:()=>Promise<void>){
    if(busy)return
    error=message=''
    busy=true
    try { await task() }
    catch(e){
      semantic=false
      data=undefined
      results=new Map()
      error=e instanceof ApiError && e.status===409?'Data changed. Refresh before editing.':e instanceof Error?e.message:'Request failed.'
    } finally {busy=false}
  }
  function refresh(start=0){
    void run(()=>load(start))
  }
  function save(action:keyof typeof states|'reset'){
    if(!current || current.split!=='train' || !data)return
    const issue=current.issue
    const payload={snapshot:data.snapshot,issue,action,route:action==='correct'?route:undefined}
    void run(async()=>{
      await api(endpoint,payload)
      await load(offset,issue)
      message='Saved. Train a new candidate to use these labels.'
    })
  }
  function updatePolicy(){
    if(!data)return
    const payload={snapshot:data.snapshot,...policy}
    void run(async()=>{
      await api(endpoint,payload,'PUT')
      await load()
      message='Scan settings saved.'
    })
  }
  function applyBatch(){
    if(!data||!checked.length||!decision||(decision==='correct'&&!batchRoutes.includes(bulkRoute)))return
    const payload={snapshot:data.snapshot,issues:checked,action:decision,route:decision==='correct'?bulkRoute:undefined}
    void run(async()=>{
      await api(endpoint,payload)
      await load(offset)
      message='Saved. Train a new candidate to use these labels.'
    })
  }
  onMount(()=>refresh())
</script>

<section class="labels" aria-busy={busy}>
  <h2><span class="step-number" aria-hidden="true">1</span> {$t('Review training labels')}</h2>
  <p>{$t('Suggestions need human review. Corrections and quarantine apply to future training. Validation labels are read-only.')}</p>
  {#if semantic || checked.length}
    <p class="flash review">{$t('Check the requested action before grouping issues. Granting and revoking access can score highly for similarity.')}</p>
  {/if}
  {#if analyzing}<p role="status">{$t('Qwen is comparing requests…')}</p>
  {:else if busy && semantic}<p role="status">{$t('Checking local E5 matches. The first scan of a large project can take several minutes.')}</p>{/if}
  {#if error}<div class="flash mismatch" role="alert">{$t(error)}</div>{/if}
  {#if message}<div class="flash" role="status">{$t(message)}</div>{/if}
  {#if data}
    <div class="counts">
      <span>{$t('Dataset version')} <b>{data.version}</b></span>
      <span>{$t('Issues')} <b>{data.total}</b></span>
      <span>{$t('Flagged')} <b>{data.flagged}</b></span>
      <span>{$t('Reviewed')} <b>{data.reviewed}</b></span>
      <span>{$t('Quarantined')} <b>{data.quarantined}</b></span>
    </div>
    <details>
      <summary>{$t('Scan settings')}</summary>
      <p>{$t('Higher thresholds flag fewer pairs. Exact duplicates are always checked.')}</p>
      <form onsubmit={e=>{e.preventDefault();updatePolicy()}}>
        <label>{$t('Word similarity threshold')}
          <input type="number" min="0.5" max="1" step="any" required disabled={busy} bind:value={policy.lexical}/>
        </label>
        <label>{$t('E5 similarity threshold')}
          <input type="number" min="0.5" max="1" step="any" required disabled={busy} bind:value={policy.semantic}/>
        </label>
        <label class="tick"><input type="checkbox" disabled={busy||(!data.semantic_available&&!policy.auto_scan)} bind:checked={policy.auto_scan}/>{$t('Include E5 before training')}</label>
        <button disabled={busy}>{$t('Save scan settings')}</button>
      </form>
      {#if !data.semantic_available}<p>{$t('Local E5 review unavailable')}</p>{/if}
    </details>
    <p>{$t('Dataset ID')} <code title={data.dataset_id}>{data.dataset_id.slice(0,12)}</code></p>
    {#if c}
      <p class="comparison">{$t('Accuracy on {n} shared issues',{n:c.n})} · {c.model} <strong>{percent(c.before)} → {percent(c.after)}</strong></p>
    {:else}
      <p>{$t('Accuracy comparison needs two compatible training runs.')}</p>
    {/if}
  {/if}
  <form onsubmit={e=>{e.preventDefault();query=search.trim().toUpperCase();refresh()}}>
    {#if data?.semantic_available}
      <label class="tick"><input type="checkbox" checked={semantic} disabled={busy} onchange={e=>{semantic=e.currentTarget.checked;query=search.trim().toUpperCase();refresh()}}/>{$t('Include local E5 matches')}</label>
    {/if}
    <label>{$t('Label queue')}
      <select disabled={busy} bind:value={filter} onchange={e=>{filter=e.currentTarget.value;query=search.trim().toUpperCase();refresh()}}>
        <option value="flagged">{$t('Flagged')}</option>
        <option value="all">{$t('All issues')}</option>
        <option value="reviewed">{$t('Reviewed')}</option>
        <option value="quarantine">{$t('Quarantined')}</option>
      </select>
    </label>
    <label>{$t('Issue key or prefix')}
      <input type="search" bind:value={search} disabled={busy} maxlength="100"/>
    </label>
    <button disabled={busy}>{$t(busy?'Loading…':'Refresh')}</button>
  </form>
  {#if data && current}
    <h3><span class="step-number" aria-hidden="true">2</span> {$t("Compare intent and route")}</h3>
    <p class="step-hint">{$t("Read the issue and check which team can resolve it. Quarantine uncertain examples to leave them out of training.")}</p>
    {#if candidates.length}
      {#if data.qwen_available}
        <div class="judge">
          <button disabled={busy} onclick={()=>analyze(candidates)}>{$t('Review page with Qwen ({n})',{n:candidates.length})}</button>
          <p>{$t('Qwen flags possible conflicts first. Only your decisions change labels.')}</p>
        </div>
      {:else}
        <p>{$t('Local Qwen review unavailable')}</p>
      {/if}
    {/if}
    {#if train.length}
      <label class="tick pick"><input type="checkbox" checked={checked.length===train.length} indeterminate={checked.length>0&&checked.length<train.length} disabled={busy} onchange={e=>{checked=e.currentTarget.checked?train.map(r=>r.issue):[];decision=bulkRoute=''}}/>{$t('Select training rows on this page')}</label>
    {/if}
    {#if checked.length}
      <div class="batch">
        <strong>{$t('Selected issues')} · {checked.length}</strong>
        <div class="actions">
          <label>{$t('Batch decision')}
            <select disabled={busy} bind:value={decision}>
              <option value="">{$t('Choose action')}</option>
              <option value="approve">{$t('Approve label')}</option>
              <option value="correct">{$t('Correct label')}</option>
              <option value="quarantine">{$t('Quarantine')}</option>
              <option value="reset">{$t('Reset decision')}</option>
            </select>
          </label>
          {#if decision==='correct'}
            <label>{$t('Replacement route')}
              <select bind:value={bulkRoute} disabled={busy}>
                <option value="">{$t('Select route')}</option>
                {#each batchRoutes as id}<option value={id}>{mapping(id)}</option>{/each}
              </select>
            </label>
          {/if}
          <button disabled={busy||!decision||(decision==='correct'&&!batchRoutes.includes(bulkRoute))} onclick={applyBatch}>{$t('Apply to selected')}</button>
          <button class="link" disabled={busy} onclick={()=>{checked=[];decision=bulkRoute=''}}>{$t('Clear selection')}</button>
        </div>
        {#if decision==='correct'&&!batchRoutes.length}<p>{$t('Select rows with a common replacement route.')}</p>{/if}
        {#if decision==='approve'}<p>{$t('Approval restores the original label on every selected issue.')}</p>{/if}
        <p>{$t('Saving a decision discards the current candidate. The active model stays in place.')}</p>
      </div>
    {/if}
    <div class="split">
      <div>
        <div class="pager">
          <button class="link" aria-label={$t('Previous page')} disabled={busy||!offset} onclick={()=>refresh(Math.max(0,offset-data!.limit))}><ArrowLeft size={16}/></button>
          <small>{offset+1}–{offset+data.rows.length} / {data.matched}</small>
          <button class="link" aria-label={$t('Next page')} disabled={busy||offset+data.limit>=data.matched} onclick={()=>refresh(offset+data!.limit)}><ArrowRight size={16}/></button>
        </div>
        <div class="queue">
          {#each queue as row (row.issue)}
            <div class="item">
              <input type="checkbox" aria-label={$t('Select issue {id}',{id:row.issue})} bind:group={checked} value={row.issue} disabled={busy||row.split!=='train'} onchange={()=>{decision=bulkRoute=''}}/>
            <button disabled={busy} aria-pressed={selected===row.issue} onclick={()=>select(row.issue)}>
              <strong>{row.issue} · {row.route}</strong>
              <small>{row.action?$t(states[row.action]):$t(row.split==='train'?'Training':'Validation')}</small>
              {#if row.reason}<span>{$t(reasons[row.reason])}</span>{/if}
              {#if results.has(row.issue)}
                <span>Qwen · {$t(conflict(row)?'Possible label conflict':verdicts[results.get(row.issue)!.verdict])}</span>
              {/if}
            </button>
            </div>
          {/each}
        </div>
      </div>
      <article>
        <h3>{current.issue} · {mapping(current.route)}</h3>
        <p>{$t(current.split==='train'?'Training':'Validation')} · {$t('Original route')} <strong>{mapping(current.original)}</strong>
          {#if current.action} · {$t(states[current.action])}{/if}</p>
        <strong>{current.summary}</strong>
        <p class="text">{current.description}</p>
        {#if current.reason}
          <div class="reason"><ShieldAlert size={16}/>{$t(reasons[current.reason])}
            {#if current.score!=null} · {percent(current.score)}{/if}
          </div>
        {/if}
        {#if peer}
          <div class="peer">
            <p>{$t('Related example')} · {peer.issue} · {mapping(peer.route)}</p>
            <strong>{peer.summary}</strong>
            <p class="text">{peer.description}</p>
          </div>
          {#if data.qwen_available}
            <div class="judge">
              <button class="link" disabled={busy} onclick={()=>analyze([current!])}>{$t('Compare pair with Qwen')}</button>
              {#if result}
                <div role="status">
                  <strong>{$t(verdicts[result.verdict])}</strong>
                  <p>{$t('Requested action')} · {$t(comparisons[result.action])}<br/>{$t('Request object')} · {$t(comparisons[result.object])}</p>
                  <p>{$t(explanations[result.reason])}</p>
                </div>
              {/if}
            </div>
          {/if}
        {/if}
        {#if !checked.length || current.split==='validation'}
          <h3><span class="step-number" aria-hidden="true">3</span> {$t("Label decision")}</h3>
        {/if}
        {#if current.split==='validation'}
          <p>{$t('Validation labels are read-only.')}</p>
        {:else if !checked.length}
          <p>{$t('Saving a decision discards the current candidate. The active model stays in place.')}</p>
          <div class="actions">
            {#if !current.action}
              <button disabled={busy} onclick={()=>save('approve')}><Check size={16}/>{$t('Approve label')}</button>
            {/if}
            {#if current.action!=='quarantine'}
              <button class="link" disabled={busy} onclick={()=>save('quarantine')}>{$t('Quarantine')}</button>
            {/if}
            {#if current.action}
              <button class="link" disabled={busy} onclick={()=>save('reset')}>{$t('Reset decision')}</button>
            {/if}
          </div>
          <div class="actions">
            <label>{$t('Replacement route')}
              <select bind:value={route} disabled={busy}>
                <option value="">{$t('Select route')}</option>
                {#each Object.keys(routes) as r}
                  {#if r!==current.route && r!==current.original}<option value={r}>{mapping(r)}</option>{/if}
                {/each}
              </select>
            </label>
            <button disabled={busy||!route} onclick={()=>save('correct')}>{$t('Correct label')}</button>
          </div>
        {/if}
      </article>
    </div>
  {:else if data}
    <p>{$t('No matching labels.')}</p>
  {/if}
</section>

<style>
  .judge{margin:12px 0}
  .judge button{max-width:100%;height:auto;white-space:normal}
  .counts,.actions,form,.pager{display:flex;flex-wrap:wrap;gap:12px;align-items:flex-end}
  .counts{padding:16px 0;border-block:1px solid var(--line);color:var(--muted)}
  b{display:block;color:var(--ink);font:600 19px var(--mono);margin-top:5px}
  .comparison{color:var(--ink)}
  label{flex:1 1 155px}
  .split{display:grid;grid-template-columns:minmax(0,1fr) minmax(0,2fr);gap:22px;margin-top:24px}
  .pager{align-items:center;justify-content:space-between}
  .item{display:grid;grid-template-columns:18px minmax(0,1fr);align-items:center;gap:8px}
  .tick{display:flex;align-items:center;gap:8px;cursor:pointer}
  .pick,details,.batch{margin-top:16px}
  summary{cursor:pointer;font-weight:600}
  input[type=checkbox]{width:16px;height:16px;flex-shrink:0;margin:0;accent-color:var(--accent)}
  form .tick{min-height:44px}
  .queue{display:grid;max-height:490px;overflow:auto;padding-inline-end:12px}
  .queue button{display:grid;text-align:left;color:var(--ink);justify-content:stretch;gap:4px;overflow-wrap:anywhere;white-space:normal}
  .queue button[aria-pressed=true]{box-shadow:inset 3px 0 var(--accent)}
  small,.queue span{font-size:12px;font-weight:450}
  article{font-size:14px;min-width:0}
  .reason{display:flex;align-items:center;color:var(--warning);font-weight:600;gap:7px}
  .reason :global(svg){flex:none}
  .text{white-space:pre-wrap;max-height:13rem;overflow:auto}
  .actions{margin-top:18px;align-items:center}
  .actions:last-child{padding-top:16px;border-top:1px solid var(--line);align-items:flex-end}
  .labels { border-radius:12px; box-shadow:none; font-variant-numeric:tabular-nums }
  .counts { display:grid; grid-template-columns:repeat(auto-fit,minmax(min(130px,100%),1fr)); gap:16px 22px; align-items:start; font-size:12px }
  .counts b { line-height:1.22; font-family:inherit; font-weight:620; font-size:23px; letter-spacing:-.03em }
  .counts span:nth-child(3) b { color:var(--accent) }
  .labels details { padding-bottom:14px; border-bottom:1px solid var(--line) }
  .labels form { margin-block:14px }
  .batch { padding:14px 0; background:none; border-block:1px solid var(--line); border-radius:0 }
  .split { gap:clamp(16px,2.4vw,36px); grid-template-columns:minmax(220px,1fr) minmax(0,2fr) }
  .pager { padding-bottom:8px; border-bottom:1px solid var(--line) }
  .queue { gap:0; scrollbar-width:thin; scrollbar-gutter:stable }
  .queue .item { border-bottom:1px solid var(--line); padding-block:4px }
  .queue button { padding:11px 12px; background:transparent; border-radius:5px; line-height:1.4 }
  .queue button:hover:enabled { color:var(--ink); background:var(--paper) }
  .queue button[aria-pressed=true] { color:var(--ink); background:var(--selected) }
  .queue small { color:var(--muted) }
  .queue span { color:var(--warning) }
  article h3 { font-size:19px; margin-bottom:6px }
  h3:has(>.step-number) { margin-top:22px }
  article>strong,.peer>strong { display:block; font-size:16px; font-weight:620; line-height:1.45; letter-spacing:-.02em }
  .peer { border-left:2px solid var(--line); background:var(--paper); padding:14px 18px; margin-top:14px }
  .peer p:first-child { margin:0 0 8px }
  .labels .text { color:var(--ink); font-size:14px; line-height:1.6; margin-bottom:8px }
  .reason { margin:18px 0 8px; font-size:13px }
  .judge [role=status] { border-block:1px solid var(--line); padding-block:14px }
  .actions button { white-space:normal; max-width:100% }
  @media(max-width:860px){
    .split { grid-template-columns:minmax(0,1fr) }
    .queue { max-height:218px }
    .counts { grid-template-columns:repeat(2,minmax(0,1fr)); gap:14px }
  }
</style>
