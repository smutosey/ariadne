<script lang="ts">
  import {onMount} from 'svelte'
  import {api, ApiError} from './workspace'
  import {t, language} from './i18n'
  import {Activity, ArrowRight, ChevronRight, RefreshCw, RotateCcw, ScanEye} from '@lucide/svelte'

  let {project, admin, openDesk}:{project:string,admin:boolean,openDesk:(id:string)=>void}=$props()
  const states=['pending','running','retrying','failed','completed'] as const
  type State=typeof states[number]
  const comparisons={match:'Agreement',mismatch:'Disagreement',review:'Human review',waiting:'Unconfirmed',outside:'Outside shadow run'}
  type Item={
    issue:string, priority:number, priority_revision:number, state:State, shadow:boolean, attempt:number, cycle_attempt:number,
    received_at:string, retry_at:string|null, completed_at:string|null, last_error:string|null,
    attempt_log:{attempt:number,at:string,reason:string}[],
    decision:string|null, reason:string|null, route:string|null, revision:number|null,
    model:string|null, artifact:string|null, actual:string|null, source:'feedback'|'resolved'|null,
    comparison:'match'|'mismatch'|'review'|null,
    history:{at:string,source:'feedback'|'jira',status:string,route:string|null,previous?:string|null,version:number|null}[]
  }
  type Report={
    enabled:boolean, counts:Record<State,number>,
    metrics:{confirmed:number,compared:number,matched:number,review:number},
    items:Item[]
  }
  const path=$derived('projects/'+encodeURIComponent(project)+'/processing')
  let data=$state<Report>()
  let busy=$state(false)
  let error=$state('')
  let status=$state('')
  let queueState=$state(''),comparison=$state(''),query=$state('')
  const kind=(item:Item)=>item.shadow?(item.comparison??'waiting'):'outside'
  const visible=$derived(data?.items.filter(item=>
    (!queueState||item.state===queueState)&&(!comparison||kind(item)===comparison)
    &&item.issue.toLowerCase().includes(query.trim().toLowerCase()))??[])
  const when=$derived(new Intl.DateTimeFormat($language,{dateStyle:'medium',timeStyle:'medium'}))
  const date=(s:string)=>when.format(new Date(s))
  const label=(s:State)=>s==='pending'?'queued':s

  async function load(action?:'retry'|'toggle'|'priority',item?:Item,priority?:number){
    if(busy)return
    busy=true
    error=status=''
    try{
      if(action==='priority'&&item){
        await api(path+'/priority',{issue:item.issue,attempt:item.attempt,priority,priority_revision:item.priority_revision},'PUT')
        status='Priority updated.'
      }else if(action==='retry'&&item){
        await api(path+'/retry',{issue:item.issue,attempt:item.attempt})
        status='Job queued for another attempt.'
      }else if(action==='toggle'&&data){
        await api(path,{enabled:!data.enabled},'PUT')
        status='Shadow settings saved.'
      }
      data=await api<Report>(path)
    }catch(e){
      data=undefined
      error=e instanceof ApiError&&e.status===409?'The queue changed. Refresh and check the job again.':
        e instanceof Error?e.message:'Request failed.'
    }finally{busy=false}
  }
  onMount(()=>{
    void load()
    const timer=setInterval(()=>{
      if(!document.hidden && data && !busy) void load()
    },10000)
    return ()=>clearInterval(timer)
  })
</script>

<div class="processing" aria-busy={busy}>
  <section>
    <div class="row">
      <h2><Activity/>{$t('Processing queue')}</h2>
      <button class="link" disabled={busy} onclick={()=>load()}><RefreshCw size={15}/>{$t('Refresh')}</button>
    </div>
    {#if status}<div class="flash" role="status">{$t(status)}</div>{/if}
    {#if error}<div class="flash mismatch" role="alert">{$t(error)}</div>{/if}
    {#if data}
      <div class="counters">
        {#each states as k}
          <button type="button" class={{failed:k==='failed'&&data.counts.failed>0}}
            aria-pressed={queueState===k} onclick={()=>queueState=queueState===k?'':k}>
            <span>{$t(label(k))}</span><b>{data.counts[k]}</b>
          </button>
        {/each}
      </div>
      <div class="shadow">
        <div>
          <div class="row">
            <h2><ScanEye/>{$t('Shadow mode')}</h2>
            {#if admin}
              <label class="inline">
                <input type="checkbox" role="switch" checked={data.enabled} disabled={busy}
                  onchange={e=>{e.currentTarget.checked=!e.currentTarget.checked; void load('toggle')}}/>
                {$t('Track new issues')}
              </label>
            {:else}
              <span class={['badge',{neutral:!data.enabled}]}>{$t(data.enabled?'Enabled':'Disabled')}</span>
            {/if}
          </div>
          <p>{$t('Compare the first suggestion with the confirmed route. Tracking applies to new issues only. Jira stays unchanged.')}</p>
        </div>
        <div class="score">
          <div class="row">
            <strong>{$t('Agreement')}</strong>
            <b>{data.metrics.compared?(data.metrics.matched*100/data.metrics.compared).toFixed(1)+'%':'—'}</b>
          </div>
          <div class="track" aria-hidden="true"><div style:width={(100*data.metrics.matched/(data.metrics.compared||1))+'%'}></div></div>
          <small>{$t('{n} of {total} routes agreed',{n:data.metrics.matched,total:data.metrics.compared})}</small>
          <small>{$t('Confirmed')} {data.metrics.confirmed} · {$t('Human review')} {data.metrics.review}</small>
        </div>
      </div>
    {:else if busy}
      <p role="status">{$t('Loading issues…')}</p>
    {/if}
  </section>
  {#if data}
    <section>
      <div class="filters">
        <label>{$t('Issue key')}<input type="search" placeholder={project+'-…'} bind:value={query}/></label>
        <label>{$t('Queue status')}
          <select bind:value={queueState}>
            <option value="">{$t('All statuses')}</option>
            {#each states as k}<option value={k}>{$t(label(k))}</option>{/each}
          </select>
        </label>
        <label>{$t('Comparison')}
          <select bind:value={comparison}>
            <option value="">{$t('All results')}</option>
            {#each Object.entries(comparisons) as [key,title]}<option value={key}>{$t(title)}</option>{/each}
          </select>
        </label>
      </div>
      <div class="row tally">
        <span aria-live="polite">{$t('Showing {count} of {total}',{count:visible.length,total:data.items.length})}</span>
        {#if query||queueState||comparison}
          <button type="button" class="link" onclick={()=>{query=queueState=comparison=''}}>{$t('Clear filters')}</button>
        {/if}
      </div>
      <div class="head grid">
        <span>{$t('Issue key')}</span><span>{$t('Queue status')}</span>
        <span>{$t('First suggestion')} → {$t('Confirmed')}</span><span>{$t('Comparison')}</span>
      </div>
      {#each visible as item (item.issue)}
        <details data-issue={item.issue}>
          <summary class="grid">
            <strong><ChevronRight size={16}/>{item.issue}</strong>
            <span class={['badge',{failed:item.state==='failed',neutral:item.state!=='completed'&&item.state!=='failed'}]}>{$t(label(item.state))}</span>
            <span class="routes">{item.route??(item.decision==='review'?$t('Human review'):'—')} <ArrowRight size={14}/> {item.actual??'—'}</span>
            <span class={['outcome',{failed:item.comparison==='mismatch',ok:item.comparison==='match'}]}>{$t(comparisons[kind(item)])}</span>
          </summary>
          <div class="body">
            <div class="row">
              <strong>{$t('Initial decision')}</strong>
              <button type="button" class="link" disabled={busy} onclick={()=>openDesk(item.issue)}>{$t('Open in duty desk')} <ArrowRight size={14}/></button>
              {#if admin && ['failed','pending','retrying'].includes(item.state)}
                <label>{$t('Queue priority')}
                  <select disabled={busy} value={String(item.priority)} onchange={e=>load('priority',item,Number(e.currentTarget.value))}>
                    <option value="0">{$t('Low')}</option>
                    <option value="1">{$t('Normal')}</option>
                    <option value="2">{$t('High')}</option>
                  </select>
                </label>
              {/if}
              {#if item.state==='failed' && admin}
                <button class="link" disabled={busy} onclick={()=>load('retry',item)}><RotateCcw size={15}/>{$t('Retry job')}</button>
              {/if}
            </div>
            <dl>
              <div><dt>{$t('Received')}</dt><dd>{date(item.received_at)}</dd></div>
              <div><dt>{$t('Completed at')}</dt><dd>{item.completed_at?date(item.completed_at):'—'}</dd></div>
              <div><dt>{$t('Active model')}</dt><dd>{item.model??'—'}{#if item.artifact}<code title={item.artifact}> {item.artifact.slice(0,8)}</code>{/if}</dd></div>
              <div><dt>{$t('Revision')}</dt><dd>{item.revision??'—'}</dd></div>
              <div><dt>{$t('Reason')}</dt><dd>{item.reason?$t(item.reason.replaceAll('_',' ')):'—'}</dd></div>
              <div><dt>{$t('Confirmation source')}</dt><dd>{item.source?$t(item.source==='feedback'?'Accepted feedback':'Resolved issue'):'—'}</dd></div>
            </dl>
            <h4>{$t('Change history')}</h4>
            {#each item.history as event}
              <div class="event">
                <time datetime={event.at}>{date(event.at)}</time>
                <span>{event.source==='jira'?'Jira':$t('Routing feedback')}{event.version!=null?' · v'+event.version:''} · {$t(event.status)}</span>
                <b>{event.previous && event.previous!==event.route ? event.previous+' → ' : ''}{event.route??'—'}</b>
              </div>
            {:else}<small>{$t('No route changes recorded.')}</small>{/each}
            <h4>{$t('Attempts')} · {item.attempt}</h4>
            <small>{$t('Attempts in this cycle')} · {item.cycle_attempt}</small>
            {#if item.last_error}<small class="failed">{$t(item.last_error.replaceAll('_',' '))}</small>{/if}
            {#if item.retry_at}<small>{$t('Next attempt')} · {date(item.retry_at)}</small>{/if}
            {#each item.attempt_log as entry}
              <div class="event"><time datetime={entry.at}>{date(entry.at)}</time><span>#{entry.attempt} · {$t(entry.reason.replaceAll('_',' '))}</span></div>
            {/each}
          </div>
        </details>
      {:else}
        <p class="no-results" role="status">{$t(data.items.length?'No issues match these filters.':'No issues have entered the queue yet.')}</p>
      {/each}
    </section>
  {/if}
</div>

<style>
  .processing { container-type:inline-size; display:grid; gap:18px; overflow-wrap:anywhere; grid-template-columns:minmax(0,1fr) }
  .counters { display:grid; grid-template-columns:repeat(5,minmax(0,1fr)); gap:4px; padding:10px 0 14px }
  .counters button { min-width:0; display:grid; grid-template-rows:1fr auto; justify-content:stretch; align-items:start; text-align:left; padding:8px 10px; color:var(--ink); background:transparent; border-radius:5px; gap:4px; line-height:1.25 }
  .counters button:hover { background:var(--paper) }
  .counters button[aria-pressed=true] { box-shadow:inset 0 -2px var(--accent); background:var(--selected) }
  .counters span,dt,small,.head,time { color:var(--muted); font-size:12px }
  .counters b { display:block; font-size:26px; font-weight:580 }
  .shadow { display:grid; grid-template-columns:1.55fr 1fr; gap:28px; align-items:center; border-top:1px solid var(--line); padding-top:20px }
  .processing .shadow p { margin:8px 0 0 }
  .processing .shadow input[role=switch] { appearance:none; margin:0; width:34px; min-width:34px; height:20px; padding:2px; background:var(--control); border:0; border-radius:15px; cursor:pointer }
  .shadow input[role=switch]::before { content:""; display:block; width:16px; height:16px; background:var(--toggle); border-radius:50% }
  .processing .shadow input[role=switch]:checked { background:var(--green) }
  .shadow input[role=switch]:checked::before { transform:translateX(14px) }
  @media(forced-colors:active){ .processing .shadow input[role=switch] { appearance:auto } }
  .shadow label { cursor:pointer }
  .score { padding:0 0 0 18px; border-left:1px solid var(--line); font-size:13px }
  .score b { font-size:20px; color:var(--green) }
  .track { margin:6px 0 10px; height:5px; background:var(--disabled); border-radius:4px; overflow:hidden }
  .track div { background:var(--green); height:100% }
  small { display:block; margin-top:4px }
  .filters { display:grid; grid-template-columns:repeat(3,minmax(0,1fr)); gap:12px; margin-bottom:6px }
  .grid { display:grid; grid-template-columns:1fr 1fr 1.65fr 1.1fr; align-items:center; justify-items:start; gap:12px }
  .head { font-weight:580; padding:8px 6px }
  details { border-top:1px solid var(--line); font-size:13px }
  summary { cursor:pointer; padding:11px 6px; list-style:none }
  summary::-webkit-details-marker { display:none }
  summary:hover, details[open] summary { background:var(--accent-wash) }
  summary strong,.routes { display:flex; align-items:center; gap:7px; flex-wrap:wrap }
  summary :global(svg) { color:var(--muted) }
  details[open] summary strong :global(svg) { transform:rotate(90deg); color:var(--accent) }
  .outcome { color:var(--muted); font-weight:540 }
  .neutral { color:var(--muted); background:var(--paper) }
  .ok { color:var(--green) }
  .counters button.failed,.failed,.failed span { color:var(--danger) }
  .badge.failed { background:var(--danger-bg) }
  .body { border-left:2px solid var(--accent-edge); padding:15px 20px; margin-bottom:14px }
  .processing dl { display:grid; grid-template-columns:repeat(3,minmax(0,1fr)); gap:12px }
  .processing dd { margin:4px 0 0; text-align:left }
  .processing code { font-size:11px; color:var(--muted) }
  h4 { margin:18px 0 6px }
  .event { display:grid; grid-template-columns:1fr 1.3fr 1fr; gap:8px; padding:8px 0; border-top:1px solid var(--line) }
    .tally { min-height:36px; font-size:12px; color:var(--muted); font-variant-numeric:tabular-nums }
  .no-results { padding:18px 0; border-top:1px solid var(--line) }
  summary:focus-visible,.counters button:focus-visible { outline:2px solid var(--accent); outline-offset:1px }
  .grid>*,.filters label,.event>* { min-width:0; max-width:100% }
  .grid strong { font:600 13px var(--mono) }
  .processing .shadow .inline { flex-wrap:wrap }
  @container (max-width:760px) {
    .score { border-left:none; padding:0 }
    .shadow { grid-template-columns:1fr; gap:12px }
    .counters { grid-template-columns:repeat(3,minmax(0,1fr)) }
    .head { display:none }
    summary.grid { grid-template-columns:minmax(0,1fr) minmax(0,1fr); gap:8px }
    .filters,dl { grid-template-columns:repeat(2,minmax(0,1fr)) }
    .filters label:first-child { grid-column:1/-1 }
    .badge { white-space:normal }
  }
  @container (max-width:480px) {
    .filters,.event,.processing dl { grid-template-columns:1fr }
    .body { padding:12px }
    .counters { grid-template-columns:1fr; gap:0 }
    .counters button { display:flex; align-items:center; justify-content:space-between; min-height:38px; padding:6px 8px; border-bottom:1px solid var(--line); border-radius:0 }
    .counters b { font-size:17px }
    .counters span { font-size:13px }
    summary.grid { grid-template-columns:minmax(0,1fr) auto; gap:5px }
    .grid .badge { max-width:118px }
    .routes,.outcome { padding-left:22px }
    .body .row label { max-width:100%; min-width:0 }
    .routes { grid-column:1/-1 }
    .outcome { grid-column:1/-1 }
  }

</style>
