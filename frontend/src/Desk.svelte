<script lang="ts">
  import {onMount,tick} from 'svelte'
  import {ArrowRight, LockKeyhole, Settings2, Check, Clock3, Inbox, RefreshCw, Search, SkipForward, Undo2} from '@lucide/svelte'
  import {api, ApiError, routeLabel, type Decision, type Project} from './workspace'
  import Routing from './Routing.svelte'
  import {t, language} from './i18n'

  let {project,path,admin,initialIssue,onreview}:{
    project:Project, path:string, admin:boolean, initialIssue?:string, onreview:(key:string)=>void
  }=$props()
  const labels={open:'Open',deferred:'Deferred',processing:'In progress',dispatched:'Dispatched',locked:'Locked'}
  type Status=keyof typeof labels
  type Item={issue:string,summary:string,version:number,route:string|null,decision:string|null,status:Status,manual:boolean}
  const reasons={
    writes_disabled:'Global writes are off for all simulator projects.',
    shadow:'Shadow mode is on. Check the Processing section.',
    manual_disabled:'Manual dispatch is off for {project}.',
    incomplete:'The routing fields do not cover the full route.'
  }
  type Restriction=keyof typeof reasons
  type Queue={revision:number,policy_revision:number,blocked:Restriction|null,blockers?:Restriction[],fields:Record<string,string>,items:Item[]}
  type CheckResult=Decision&{confidence?:number|null,revision?:number,source_version?:number|null,ticket?:{author?:string|null}}
  type Receipt={issue:string,route:string,status:'applied',fields:string[],transition:'dispatch',commented:false,version:number}

  let queue=$state<Queue>(), selected=$state<Item>(), result=$state<CheckResult>(), receipt=$state<Receipt>()
  let status=$state<Status|'all'>('open'), search=$state(''), route=$state('')
  let loading=$state(false), checking=$state(false), sending=$state(false), preview=$state(false)
  let error=$state(''), notice=$state(''), outdated=$state(false)
  let panel=$state<HTMLElement>(), list=$state<HTMLDivElement>(), confirmation=$state<HTMLElement>()
  let sequence=0
  let changed=$state(false)
  const pending=$derived(!!selected && (changed || preview || sending))
  function discardSelection(){
    return !pending || confirm($t('Discard the selected route?'))
  }
  const busy=$derived(loading||sending)
  const rows=$derived(queue?.items??[])
  const query=$derived(search.trim().toLowerCase())
  const visible=$derived(rows.filter(row=>(status==='all'||row.status===status)&&
    (!query||(row.issue+' '+row.summary).toLowerCase().includes(query))))
  const current=$derived(visible.findIndex(row=>row.issue===selected?.issue))
  const fields=$derived(Object.hasOwn(project.profile.routes,route)?project.profile.routes[route]:undefined)
  const suggested=$derived(result?.decision==='suggest'?result.route:null)
  const counts=$derived(Object.keys(labels).map(k=>({status:k as Status,count:rows.filter(r=>r.status===k).length})))
  const restrictions=$derived(queue?.blockers??(queue?.blocked?[queue.blocked]:[]))
  const blocked=$derived(restrictions.length>0)
  let settings=$state<HTMLDialogElement>()
  let editing=$state(false)

  async function openSettings(){
    if(!admin||busy)return
    editing=true
    await tick()
    settings?.showModal()
  }
  function closeSettings(){
    if(!settings||settings.querySelector('.routing[aria-busy=true]'))return
    if(settings.querySelector('[data-settings-dirty=true]')&&!confirm($t('Discard routing changes?')))return
    settings.close()
    editing=false
    void recheck()
  }
  async function recheck(){
    if(!selected||busy)return
    const item=selected
    loading=true
    error=''
    try{
      const latest=await api<Queue>(path+'/desk')
      const currentItem=latest.items.find(row=>row.issue===item.issue)
      if(latest.revision!==project.revision||currentItem?.version!==item.version||currentItem.status!=='open'){
        outdated=true
        error='The queue changed. Refresh and check the job again.'
        return
      }
      queue=latest
      selected=rows.find(row=>row.issue===item.issue)
      outdated=false
    }catch(e){outdated=true;error=message(e)}
    finally{
      loading=false
      await tick()
      confirmation?.focus({preventScroll:true})
    }
  }
  const percent=(n:number|null|undefined)=>n==null?'—':new Intl.NumberFormat($language,{style:'percent',maximumFractionDigits:1}).format(n)
  const message=(e:unknown)=>e instanceof ApiError&&e.status===409?'The queue changed. Refresh and check the job again.':
    e instanceof Error?e.message:'Request failed.'

  function reset(){
    sequence++
    changed=false
    result=selected=receipt=undefined
    checking=preview=false
    route=''
  }
  async function pick(item:Item,focus=true){
    if(busy||!discardSelection())return
    reset()
    selected=item
    error=notice=''
    const token=sequence
    checking=item.status==='open'||item.status==='deferred'||item.version===0
    await tick()
    if(token!==sequence)return
    if(focus)panel?.focus({preventScroll:true})
    if(focus&&panel&&panel.getBoundingClientRect().top>window.innerHeight/2)panel.scrollIntoView({block:'start'})
    if(!checking)return
    try{
      const data=await api<CheckResult>(path+'/check',{issue:item.issue})
      if(token!==sequence)return
      if((data.revision!=null&&data.revision!==queue?.revision)||
        (data.source_version!=null&&data.source_version!==item.version)){
        outdated=true
        error='The queue changed. Refresh and check the job again.'
        return
      }
      result=data
      if(data.decision==='suggest'&&data.route&&Object.hasOwn(project.profile.routes,data.route))route=data.route
    }catch(e){if(token===sequence)error=message(e)}
    finally{if(token===sequence)checking=false}
  }
  async function refresh(prefer?:string,exact=false){
    if(busy||!discardSelection())return
    loading=true
    error=notice=''
    reset()
    try{
      queue=await api<Queue>(path+'/desk')
      outdated=queue.revision!==project.revision
      if(outdated){error='Settings changed. Refresh and try again.';return}
      const item=rows.find(row=>row.issue===prefer)
      if(exact&&prefer&&!item){error='This issue is missing from the inbox. Refresh or choose another issue.';return}
      if(exact&&item){status=item.status;search=''}
      if(exact&&!prefer&&!visible.length&&rows.length)status='all'
      loading=false
      const next=visible.find(row=>row.issue===prefer)??visible[0]
      if(next)void pick(next,false)
    }catch(e){queue=undefined;error=message(e)}
    finally{loading=false}
  }
  function filter(){
    if(!outdated)error=notice=''
    if(current<0)reset()
  }
  function next(){
    const row=visible[(current+1)%visible.length]
    if(row)void pick(row)
  }
  function nextOpen(){
    search=''
    status='open'
    const row=visible[0]
    if(row)void pick(row)
    else reset()
  }
  async function defer(item:Item){
    if(busy||outdated||!discardSelection())return
    const deferred=item.status==='open'
    sending=true
    error=notice=''
    try{
      const response=await api<{deferred:boolean}>(path+'/desk/defer',{issue:item.issue,version:item.version,deferred})
      const index=current
      item.status=response.deferred?'deferred':'open'
      sending=false
      if(!response.deferred){
        status='open'
        void pick(item)
      }else{
        reset()
        const following=visible[index]??visible[0]
        if(following)void pick(following,false)
      }
      notice=$t(response.deferred?'Deferred {issue}.':'Returned {issue} to the queue.',{issue:item.issue})
    }catch(e){error=message(e);outdated=true}
    finally{sending=false}
  }
  async function dispatch(item:Item){
    if(!queue||blocked||busy||outdated||!fields||item.status!=='open'||!preview||!result)return
    sending=true
    error=notice=''
    try{
      const applied=await api<Receipt>(path+'/desk/dispatch',{
        issue:item.issue,route,revision:queue.revision,policy_revision:queue.policy_revision,version:item.version
      })
      item.route=applied.route
      item.status='dispatched'
      item.version=applied.version
      item.manual=true
      reset()
      receipt=applied
      await tick()
      panel?.focus()
    }catch(e){error=message(e);preview=false;outdated=true}
    finally{sending=false}
  }
  // Refresh only an idle queue. Never replace the issue the operator is reading.
  onMount(()=>{
    void refresh(initialIssue,true)
    const timer=setInterval(()=>{
      if(!document.hidden&&!busy&&!error&&!receipt&&!search&&status==='open'&&!selected)void refresh()
    },30000)
    return ()=>{clearInterval(timer);sequence++}
  })
</script>

<div class="shift" data-testid="desk" data-desk-dirty={pending}>
  {#if error}
    <div role="alert" class="flash mismatch">{$t(error)}
      <button class="link" disabled={busy} onclick={()=>refresh(selected?.issue)}>{$t('Refresh')}</button>
    </div>
  {/if}
  {#if notice}<div class="flash" role="status">{notice}</div>{/if}
  {#if blocked&&!preview}
    <div class="policy" data-testid="desk-policy"><LockKeyhole size={15}/>{$t('Preview only. Dispatch is currently unavailable.')}</div>
  {/if}
  <div class="split">
    <section class="queue" aria-busy={loading}>
      <div class="row">
        <h2><Inbox size={18}/>{$t('Incoming issues')}</h2>
        <button type="button" class="link" aria-label={$t('Refresh')} title={$t('Refresh')} disabled={busy} onclick={()=>refresh(selected?.issue)}><RefreshCw size={16}/></button>
      </div>
      <fieldset disabled={busy}>
        <label class="find"><Search size={16}/><input aria-label={$t('Search issues')} type="search" placeholder={$t('Search by key or summary')} bind:value={search} oninput={e=>{if(pending&&!discardSelection()){e.currentTarget.value=search;return}search=e.currentTarget.value;filter()}}/></label>
        <select aria-label={$t('Issue status')} bind:value={status} onchange={e=>{if(!discardSelection()){e.currentTarget.value=status;return}status=e.currentTarget.value as Status|'all';filter()}}>
          {#each counts as group}<option value={group.status}>{$t(labels[group.status])} · {group.count}</option>{/each}
          <option value="all">{$t('All issues')} · {rows.length}</option>
        </select>
      </fieldset>
      <div class="items" bind:this={list}>
        {#each visible as item (item.issue)}
          <button type="button" data-testid="desk-item" data-issue={item.issue} disabled={busy||outdated}
            aria-pressed={selected?.issue===item.issue} onclick={()=>pick(item)}>
            <span class="row"><strong>{item.issue}</strong><span class={['state',item.status]}>{$t(labels[item.status])}</span></span>
            <span class="subject">{item.summary}</span>
            <small>{item.route ? routeLabel(project.profile,item.route) : $t(item.decision==='review'?'Human review':'Pending')}</small>
          </button>
        {:else}
          <p>{$t(loading?'Loading issues…':'No issues match these filters.')}</p>
          {#if !loading&&rows.length}
            <button type="button" class="link" onclick={()=>{search='';status='all';filter()}}>{$t('Clear filters')}</button>
          {/if}
        {/each}
      </div>
    </section>
    <section class="detail" data-testid="desk-detail" bind:this={panel} tabindex="-1" aria-busy={checking||sending}>
      {#if receipt}
        <div data-testid="desk-result" role="status">
          <h2><Check/>{$t('Dispatched')} · {receipt.issue}</h2>
          <p>{$t('Route')} · <strong>{routeLabel(project.profile,receipt.route)}</strong> · v{receipt.version}</p>
          <p>{$t('Updated fields')} · {receipt.fields.join(', ')}</p>
        </div>
        <button disabled={!rows.some(r=>r.status==='open')} onclick={nextOpen}>{$t('Next issue')} <ArrowRight size={16}/></button>
      {:else if selected}
        {const item=$derived(selected)}
        <div class="row">
          <span class="key">{item.issue}</span>
          <span class={['state',item.status]}>{$t(labels[item.status])}{#if item.version} · v{item.version}{/if}</span>
          <button class="link skip" disabled={busy||visible.length<2} onclick={next}>{$t('Skip')}<SkipForward size={15}/></button>
        </div>
        <h2 class="subject-title">{result?.ticket?.summary||item.summary}</h2>
        {#if item.status==='open'||item.status==='deferred'||item.version===0}
          {#if checking}
            <p role="status">{$t('Checking Jira issue…')}</p>
          {:else if result}
            <small>{$t('Reporter')} · {result.ticket?.author||$t('Not provided')}</small>
            <p class="description">{result.ticket?.description||$t('No description provided.')}</p>
            <div class="recommendation">
              <div><small>{$t('Suggested route')}</small><strong>{suggested ? routeLabel(project.profile,suggested) : $t('Human review')}</strong></div>
              <div><small>{$t('Confidence')}</small><strong>{percent(result.confidence)}</strong></div>
              <span>{$t(result.reason.replaceAll('_',' '))}</span>
            </div>
            <details>
              <summary>{$t('Similar issues')} · {result.similar.length}</summary>
              <ul>
                {#each result.similar as match}
                  <li><span class="key">{match.id}</span><span>{match.summary}</span><b>{percent(match.score)}</b></li>
                {:else}
                  <li class="none">{$t('No similar issues to display.')}</li>
                {/each}
              </ul>
            </details>
          {/if}
          {#if item.version===0}
            <p>{$t('Built-in example. Create an issue in the Jira simulator to test dispatch.')}</p>
          {:else if item.status==='deferred'}
            <button disabled={busy||outdated} onclick={()=>defer(item)}><Undo2 size={16}/>{$t('Return to queue')}</button>
          {:else if preview&&fields}
            <div class="preview" data-testid="desk-preview" tabindex="-1" bind:this={confirmation}>
              <h3>{item.issue} → {routeLabel(project.profile,route)}</h3>
              <dl>
                {#each Object.entries(fields) as [id,value]}
                  <dt>{queue?.fields[id]||id}{#if queue?.fields[id]&&queue.fields[id]!==id}<small>{id}</small>{/if}</dt>
                  <dd>{Array.isArray(value)?value.join(', '):value}</dd>
                {/each}
              </dl>
              <div class="policy-status" role="status" id="dispatch-status">
                {#if loading}
                  <p>{$t('Checking dispatch settings…')}</p>
                {:else if outdated}
                  <p>{$t(error)}</p>
                {:else if blocked}
                  <div class="restrictions" data-testid="desk-blockers">
                    <strong><LockKeyhole size={16}/>{$t('Dispatch unavailable')}</strong>
                    {#each restrictions as reason}
                      <div>{$t(reasons[reason],{project:project.profile.project})}</div>
                    {/each}
                    {#if admin && restrictions.some(r=>r!=='shadow')}
                      <button type="button" class="link" data-testid="desk-settings" aria-haspopup="dialog" onclick={openSettings}>
                        <Settings2 size={15}/>{$t('Open routing settings')}
                      </button>
                    {:else if !admin}
                      <div>{$t('Ask an administrator to check these settings.')}</div>
                    {/if}
                    <button class="link" type="button" onclick={recheck}><RefreshCw size={14}/>{$t('Check again')}</button>
                  </div>
                {:else}
                  <p>{$t('Confirming updates these fields and dispatches the issue in the simulator. No comment will be posted.')}</p>
                {/if}
              </div>
              <div class="actions">
                <button class="confirm-route" disabled={busy||outdated||blocked} aria-describedby="dispatch-status" onclick={()=>dispatch(item)}>
                  {#if blocked||outdated}<LockKeyhole size={16}/>{:else}<Check size={16}/>{/if}{$t('Confirm route')}
                </button>
                <button class="link" disabled={busy} onclick={()=>preview=false}>{$t('Cancel')}</button>
              </div>
            </div>
          {:else}
            <label>{$t('Route')}
              <select aria-label={$t('Route')} bind:value={route} onchange={e=>changed=e.currentTarget.value!==(suggested??'')} disabled={!result||busy||outdated}>
                <option value="">{$t('Select a route')}</option>
                {#each Object.keys(project.profile.routes) as name}<option value={name}>{routeLabel(project.profile,name)}</option>{/each}
              </select>
            </label>
            <div class="actions">
              <button disabled={!fields||busy||outdated||!result} onclick={async()=>{preview=true;await tick();confirmation?.focus()}}>{$t('Preview route')}<ArrowRight size={16}/></button>
              <button class="link" disabled={busy||outdated||checking} onclick={()=>defer(item)}><Clock3 size={15}/>{$t('Defer')}</button>
              <button class="link" disabled={busy||outdated||checking} onclick={()=>onreview(item.issue)}>{$t('Suggest a correction')}</button>
            </div>
          {/if}
        {:else}
          <p>{$t('Route')} · <strong>{item.route ? routeLabel(project.profile,item.route) : '—'}</strong></p>
          <p>{$t(item.status==='dispatched'?(item.manual?'Dispatched by an operator.':'Dispatched automatically.'):item.status==='processing'?'Processing is underway. Refresh to see the result.':'This issue cannot be dispatched manually.')}</p>
        {/if}
      {:else}
        <div class="empty">
          <Inbox size={24}/>
          <strong>{$t(loading?'Loading issues…':visible.length?'Select an issue to see its details.':'No issues match these filters.')}</strong>
          {#if visible.length}<button class="link" onclick={next}>{$t('Next issue')} <ArrowRight size={15}/></button>{/if}
        </div>
      {/if}
    </section>
  </div>
</div>
{#if admin && editing}
  <dialog class="desk-routing" bind:this={settings} aria-labelledby="desk-title" oncancel={e=>{e.preventDefault();closeSettings()}}>
    <div class="row modal-title">
      <h2 id="desk-title">{$t('Routing')} · {project.profile.project}</h2>
      <button class="link" type="button" onclick={closeSettings}>{$t('Back to {issue}',{issue:selected?.issue??''})}</button>
    </div>
    <Routing project={project.profile.project}/>
  </dialog>
{/if}
<style>
  .policy,.restrictions strong { display:flex; align-items:center; gap:8px }
  .restrictions { margin-top:14px; padding:12px; border-radius:8px; background:var(--warning-bg); color:var(--warning); font-size:13px; line-height:1.55 }
  .restrictions strong { margin-bottom:5px; font-size:14px }
  .restrictions .link { color:var(--accent-strong); margin:6px 12px 0 0; display:inline-flex; padding-inline:0; text-align:left }
  .preview .confirm-route:disabled { background:var(--disabled); color:var(--muted); opacity:1; cursor:not-allowed }
  .desk-routing { width:min(1050px,96vw); max-width:96vw; max-height:92dvh; color:var(--ink); background:var(--paper); border:0; padding:0 clamp(12px,2vw,24px) 20px; border-radius:14px; overscroll-behavior:contain }
  .desk-routing::backdrop { background:var(--scrim) }
  .modal-title { position:sticky; top:0; z-index:2; padding:14px 0; margin-bottom:14px; border-bottom:1px solid var(--line); background:var(--paper) }
  .desk-routing:has(:global(.routing[aria-busy=true])) .modal-title button { opacity:.6; cursor:wait }

  .shift { container-type:inline-size; overflow-wrap:anywhere; font-size:14px }
  .split { display:grid; grid-template-columns:minmax(250px, 32%) minmax(0,1fr); align-items:start; gap:16px }
  .queue { padding:16px }
  .queue h2 { font-size:16px }
  .queue fieldset { gap:8px; margin:12px 0 }
  .queue select,.queue input { margin-top:0; min-height:40px; font-size:13px }
  .find { position:relative }
  .find input { padding-left:34px }
  .find :global(svg) { position:absolute; left:10px; top:12px; color:var(--muted) }
  .items { max-height:clamp(280px,52vh,670px); overflow:auto; scrollbar-width:thin }
  .items button[data-issue] { width:100%; display:grid; justify-content:stretch; grid-template-columns:minmax(0,1fr); text-align:left; background:transparent; color:var(--ink); border-top:1px solid var(--line); border-radius:0; padding:12px 10px; gap:5px }
  .items button[data-issue]:hover:enabled { background:var(--paper) }
  .items button[aria-pressed=true] { box-shadow:inset 3px 0 var(--accent); background:var(--selected) }
  .items button:focus-visible { outline-offset:-3px }
  .items button strong { font:600 13px var(--mono) }
  .subject { font-weight:520; line-height:1.4; display:-webkit-box; line-clamp:2; -webkit-line-clamp:2; -webkit-box-orient:vertical; overflow:hidden }
  small,.state { font-weight:480; color:var(--muted); font-size:12px }
  .state.dispatched { color:var(--green) }
  .state.deferred { color:var(--warning) }
  .state.locked { color:var(--danger) }
  .skip { margin-left:auto }
  .detail { scroll-margin-block:14px }
  .subject-title { margin:12px 0 6px; font-size:21px; line-height:1.32 }
  .detail .description { white-space:pre-wrap; font-size:14px; line-height:1.6; margin:14px 0 20px; max-height:13rem; overflow:auto }
  .recommendation { display:grid; grid-template-columns:minmax(0,1fr) auto; gap:6px 12px; padding:14px 0; border-top:1px solid var(--line) }
  .recommendation strong { display:block; font-size:18px; font-variant-numeric:tabular-nums }
  .recommendation div+div { text-align:right }
  .recommendation span { grid-column:1/-1; color:var(--muted); font-size:13px }
  .policy { margin-bottom:16px; padding:11px 14px; background:var(--warning-bg); color:var(--warning); border-left:3px solid var(--warning-edge); font-size:13px }
  details { margin-bottom:18px; border-block:1px solid var(--line) }
  summary { font-size:13px; font-weight:600; padding-block:12px; cursor:pointer }
  .actions { display:flex; flex-wrap:wrap; gap:8px 14px; margin-top:14px }
  .preview { padding:14px; border-left:3px solid var(--accent); background:var(--accent-wash) }
  .preview:has(.restrictions) { border-left-color:var(--warning-edge); background:var(--subtle) }
  .preview dl { display:grid; grid-template-columns:minmax(0,1fr) minmax(0,1fr); margin:10px 0; gap:6px 14px }
  .preview dd { margin:0; text-align:left; font-weight:600 }
  .preview dt small { display:block; font-family:var(--mono) }
  .detail .preview p { margin:12px 0 0 }
  @container(max-width:750px){
    .split { grid-template-columns:minmax(0,1fr) }
    .items { max-height:180px }
    .queue fieldset { grid-template-columns:repeat(2,minmax(0,1fr)) }
    .subject-title { font-size:18px }
  }
  @container(max-width:475px){
    .queue fieldset { grid-template-columns:minmax(0,1fr) }
    .queue,.detail { padding:14px }
    .actions button { min-height:42px }
    .actions button:first-child { width:100% }
    .recommendation { grid-template-columns:1fr 1fr }
    .preview dl { grid-template-columns:minmax(0,1fr) }
    .preview dd { margin-bottom:6px }
    li { grid-template-columns:minmax(0,1fr) auto }
    li span:nth-child(2) { grid-row:2; grid-column:1/-1 }
    .key { justify-self:start }
  }
</style>
