<script lang="ts">
  import {onMount} from 'svelte'
  import {t} from './i18n'
  import {api} from './workspace'
  import {ChartNoAxesCombined,RefreshCw,ChevronLeft,ChevronRight} from '@lucide/svelte'
  import Impact, {type ImpactData} from './Impact.svelte'
  import Health, {type HealthData} from './Health.svelte'

  let {path}:{path:string}=$props()
  type Counts={
    routing_errors:number,total:number,completed:number,suggest:number,review:number,failed:number,applied:number,
    dispatched:number,commented:number,corrections:number,confirmed:number,correct:number,
    accuracy:number|null,coverage:number|null,automation_rate:number|null
  }
  type Route={
    id:string,predicted:number,previous:number,actual:number,correct:number,confirmed_predictions:number,
    precision:number|null,recall:number|null,f1:number|null
  }
  type Shape={samples:number,mean_summary_chars:number|null,empty_description_rate:number|null}
  type Report={
    input:{current:Shape,previous:Shape},
    unavailable:false,
    days:number,from:string,to:string,summary:Counts,daily:Array<Counts & {date:string}>,
    versions:Array<Counts & {model:string|null,artifact:string|null}>,routes:Route[],
    matrix:{actual:string,predicted:string|null,count:number}[],
    queue:{pending:number,running:number,retrying:number,failed:number},
    feedback:{pending:number,accepted:number,rejected:number},
    impact:ImpactData,health:HealthData
  }
  type Score={id:string,support:number,precision:number|null,recall:number|null,f1:number|null,no_score:number}
  type Model={name:string,n:number,per_class?:Score[],confusion?:Record<string,Record<string,number>>}
  let report=$state<Report>(),models=$state<Model[]>([]), name=$state(''), candidate=$state(false)
  let offline=$state<HealthData>()
  let busy=$state(false), error=$state(''), days=$state(30)
  let measure=$state<'total'|'accuracy'|'automation_rate'>('total')
  let day=$state(0)
  const selected=$derived(models.find(m=>m.name===name))
  const percent=(n:number|null)=>n==null?'—':(100*n).toFixed(1)+'%'
  const maximum=$derived(Math.max(1,...(report?.daily.map(item=>item.total)??[])))
  const peak=$derived((report?.routes??[]).reduce((max,r)=>Math.max(max,r.predicted,r.previous),1))
  const columns=$derived(report?.routes.filter(r=>r.confirmed_predictions>0)??[])
  const caption=(point:Counts & {date:string})=>point.date+' · '+(measure==='total'?point.total:percent(point[measure]))
  const daily=$derived(report?.daily[day])
  const cells=$derived.by(()=>{
    const matrix=new Map<string,Map<string|null,number>>()
    for(const entry of report?.matrix??[]){
      const row=matrix.get(entry.actual)??new Map<string|null,number>()
      row.set(entry.predicted,entry.count)
      matrix.set(entry.actual,row)
    }
    return matrix
  })
  let chart=$state<HTMLDivElement>()
  function moveDay(next:number,focus=false){
    if (!report?.daily.length) return
    day=Math.max(0,Math.min(next,report.daily.length-1))
    if (focus) chart?.querySelectorAll('button')[day]?.focus()
  }
  function navigate(event:KeyboardEvent){
    const steps:Record<string,number>={ArrowLeft:day-1,ArrowRight:day+1,Home:0,End:(report?.daily.length??1)-1}
    if (!Object.hasOwn(steps,event.key))return
    event.preventDefault()
    moveDay(steps[event.key],true)
  }
  async function load(period=days){
    busy=true;error='';offline=undefined
    try{
      const [data,p]=await Promise.all([api<Report|{unavailable:true,health:HealthData}>(path+'/analytics?days='+period),api<{models:Model[],candidate:boolean,model:string|null}>(path)])
      if(data.unavailable){offline=data.health;report=undefined;models=[];error='Analytics unavailable. Check the simulator connection.';return}
      report=data;days=data.days;day=data.daily.length-1
      models=p.models;candidate=p.candidate
      if(!models.some(m=>m.name===name)) name=(!candidate&&p.model)||models[0]?.name||''
    }catch(e){error=(e as Error).message;report=undefined;models=[]}finally{busy=false}
  }
  onMount(()=>{void load(days)})
</script>
<div class="analytics" aria-busy={busy}>
  <section class="overview">
    <div class="row">
      <h2><ChartNoAxesCombined/>{$t('First decisions')}</h2>
      <div class="actions">
        <div class="period">
          {#each [7,30,90] as length}
            <button disabled={busy} aria-pressed={days===length} onclick={()=>load(length)}>{$t('{n} days',{n:length})}</button>
          {/each}
        </div>
        <button class="link" disabled={busy} onclick={()=>load(days)}><RefreshCw size={15}/>{$t('Refresh')}</button>
      </div>
    </div>
    {#if error}<p role="alert">{$t(error)}</p>{/if}
    {#if report}
      <p>{$t('Grouped by arrival date')} · {report.from} — {report.to} UTC</p>
      <div class="figures">
        <div>{$t('Incoming issues')}<strong>{report.summary.total}</strong>{$t('Completed')} · {report.summary.completed}</div>
        <div>{$t('Coverage')}<strong>{percent(report.summary.coverage)}</strong>{$t('Suggested')} · {report.summary.suggest}</div>
        <div>{$t('Automation rate')}<strong>{percent(report.summary.automation_rate)}</strong>{$t('Issues changed')} · {report.summary.applied}</div>
        <div>{$t('Confirmed accuracy')}<strong>{percent(report.summary.accuracy)}</strong>{$t('Correct')} · {report.summary.correct} / {report.summary.confirmed}</div>
      </div>
      <div class="row">
        <h3>{$t('Daily trend')}</h3>
        <select aria-label={$t('Daily trend')} bind:value={measure}>
          <option value="total">{$t('Incoming issues')}</option>
          <option value="accuracy">{$t('Confirmed accuracy')}</option>
          <option value="automation_rate">{$t('Automation rate')}</option>
        </select>
      </div>
      <div class="chart" bind:this={chart} role="group" aria-label={$t('Daily trend')}>
        {#each report.daily as point,i}
          <button title={caption(point)} aria-label={caption(point)} aria-pressed={i===day} class={{missing:point[measure]===null}}
            tabindex={day===i?0:-1} onkeydown={navigate} onfocus={()=>day=i} onpointerenter={e=>{if(e.pointerType==='mouse' && !chart?.matches(':focus-within'))day=i}} onclick={()=>day=i}>
            <span style:height={(point[measure]??0)*100/(measure==='total'?maximum:1)+'%'}></span>
          </button>
        {/each}
      </div>
      <div class="axis"><span>{report.from}</span><span>{measure==='total'?maximum:'100%'} {$t('scale')}</span><span>{report.to}</span></div>
      {#if daily}
        <div class="detail">
          <div class="step">
            <button disabled={day<=0} aria-label={$t('Previous day')} onclick={()=>moveDay(day-1)}><ChevronLeft size={16}/></button>
            <strong aria-live="polite">{daily.date}</strong>
            <button disabled={day>=report.daily.length-1} aria-label={$t('Next day')} onclick={()=>moveDay(day+1)}><ChevronRight size={16}/></button>
          </div>
          <span>{$t('Incoming issues')} <b>{daily.total}</b></span>
          <span>{$t('Confirmed accuracy')} <b>{percent(daily.accuracy)}</b> ({daily.correct}/{daily.confirmed})</span>
          <span>{$t('Automation rate')} <b>{percent(daily.automation_rate)}</b> ({daily.applied}/{daily.completed})</span>
        </div>
      {/if}
    {/if}
  </section>
  {#if offline}<Health data={offline}/>{/if}
  {#if report}

    <section>
      <div class="columns">
        <div>
          <h2>{$t('Routing outcomes')}</h2>
          {#each [['Human review',report.summary.review],['Dispatched',report.summary.dispatched],['Published comments',report.summary.commented],['Issues with corrections',report.summary.corrections],['Failed jobs',report.summary.failed],['Routing errors',report.summary.routing_errors]] as [label,n]}
            <div class="stat">{$t(String(label))}<b>{n}</b></div>
          {/each}
        </div>
        <div>
          <h2>{$t('Routing feedback')}</h2>
          {#each ['accepted','rejected','pending'] as k}
            <div class="stat">{$t(k)}<b>{report.feedback[k as keyof Report['feedback']]}</b></div>
          {/each}
        </div>
        <div>
          <h2>{$t('Queue now')}</h2>
          {#each ['pending','running','retrying','failed'] as k}
            <div class="stat">{$t(k)}<b>{report.queue[k as keyof Report['queue']]}</b></div>
          {/each}
        </div>
      </div>
      <p>{$t('Coverage and automation use completed issues. Changes include fields, transitions and comments. The current queue spans all dates.')}</p>
    </section>
    {#key report}
      <Impact {path} data={report.impact} reload={load}/>
    {/key}
    <section>
      <h2>{$t('Decisions by model version')}</h2>
      <p>{$t('Model matches and deferrals are grouped by version. Rules and other decisions appear separately.')}</p>
      <div class="overflow">
        <table class="versions" aria-label={$t('Decisions by model version')}>
          <thead><tr>
            {#each ['Model','Version','Completed','Coverage','Confirmed','Correct','Accuracy','Issues with corrections'] as label}
              <th>{$t(label)}</th>
            {/each}
          </tr></thead>
          <tbody>
            {#each report.versions as v}
              <tr><th scope="row">{v.model??$t('Rules and other decisions')}</th><td><code title={v.artifact??''}>{v.artifact?.slice(0,10)??'—'}</code></td>
                <td>{v.completed}</td><td>{percent(v.coverage)}</td><td>{v.confirmed}</td><td>{v.correct}</td>
                <td>{percent(v.accuracy)}</td><td>{v.corrections}</td></tr>
            {/each}
          </tbody>
        </table>
      </div>
    </section>
    <section>
      <h2>{$t('Route distribution')}</h2>
      <p>{$t('First suggestions compared with the preceding period of equal length. Class metrics use confirmed outcomes only.')}</p>
      <div class="overflow">
        <table class="distribution" aria-label={$t('Route distribution')}>
          <thead><tr>{#each ['Route','Previous period','Selected period','Change','Actual','Confirmed predictions','Correct share of suggestions','Recall','F1'] as label}
            <th>{$t(label)}</th>
          {/each}</tr></thead>
          <tbody>
            {#each report.routes as r}
              <tr><th scope="row">{r.id}</th>
                <td>{r.previous}</td>
                <td><div class="range"><meter aria-hidden="true" min="0" max={peak} value={r.predicted}></meter>{r.predicted}</div></td>
                <td class={{change:r.predicted!==r.previous}}>{r.predicted>r.previous?'+':''}{r.predicted-r.previous}</td>
                <td>{r.actual}</td><td>{r.confirmed_predictions}</td>
                <td>{percent(r.precision)}</td><td>{percent(r.recall)}</td><td>{percent(r.f1)}</td></tr>
            {/each}
          </tbody>
        </table>
      </div>
      <h3>{$t('Incoming text')}</h3>
      <p>{$t('Only issues with recorded measurements are counted. Earlier records may have no measurements.')}</p>
      <div class="overflow">
        <table class="input-shape" aria-label={$t('Incoming text')}>
          <thead><tr><th>{$t('Period')}</th><th>{$t('Measured issues')}</th><th>{$t('Mean summary length')}</th><th>{$t('Empty descriptions')}</th></tr></thead>
          <tbody>
            {#each [report.input.previous,report.input.current] as row,i}
              <tr><th scope="row">{$t(i?'Selected period':'Previous period')}</th>
                <td>{row.samples}</td><td>{row.mean_summary_chars?.toFixed(1)??'—'}</td><td>{percent(row.empty_description_rate)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
      <h3>{$t('Confirmed routes vs. first suggestions')}</h3>
      {#if report.summary.confirmed}
        <p>{$t('Rows show confirmed routes. Columns show the first suggestion or a request for human review.')}</p>

        <div class="overflow">
          <table class="matrix" aria-label={$t('Confirmed routes vs. first suggestions')}>
            <thead><tr><th>{$t('Route')}</th>{#each columns as c}<th>{c.id}</th>{/each}<th>{$t('Human review')}</th></tr></thead>
            <tbody>
              {#each cells as [id,row]}
                <tr><th scope="row">{id}</th>
                  {#each columns as c}

                    <td class={{correct:id===c.id&&!!row.get(c.id),wrong:id!==c.id&&!!row.get(c.id)}}>{row.get(c.id)??0}</td>
                  {/each}
                  <td>{row.get(null)??0}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {:else}
        <p>{$t('No confirmed routes in this period.')}</p>
      {/if}
    </section>
    <Health data={report.health}/>
  {/if}
{#if models.length}
<section>
  <div class="row"><h2>{$t('Validation by route')}</h2>
    <select aria-label={$t('Model')} bind:value={name}>{#each models as m}<option>{m.name}</option>{/each}</select>
  </div>
  <p>{candidate?$t('Pending model bundle'):$t('Active model bundle')} · {$t('Top prediction before review thresholds. Rows are actual routes and columns are predictions.')}</p>
  {#if selected?.per_class && selected.confusion}
    <div class="overflow">
      <table aria-label={$t('Validation by route')}>
        <thead><tr><th>{$t('Route')}</th><th>{$t('Examples')}</th><th>{$t('Precision')}</th><th>{$t('Recall')}</th><th>F1</th>
          {#each selected.per_class as col}<th>{col.id}</th>{/each}<th>{$t('No score')}</th></tr></thead>
        <tbody>
          {#each selected.per_class as row}
            <tr><th scope="row">{row.id}</th><td>{row.support}</td><td>{percent(row.precision)}</td><td>{percent(row.recall)}</td><td>{percent(row.f1)}</td>
              {#each selected.per_class as col}
                <td class={{correct:row.id===col.id&&!!selected.confusion[row.id]?.[col.id],wrong:row.id!==col.id&&!!selected.confusion[row.id]?.[col.id]}}>{selected.confusion[row.id]?.[col.id]??0}</td>
              {/each}
              <td>{row.no_score}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {:else}<p>{$t('No per-route metrics in this model bundle.')}</p>{/if}
</section>
{/if}
</div>

<style>
  .analytics { display:grid; grid-template-columns:minmax(0,1fr); gap:16px; font-variant-numeric:tabular-nums }
  .analytics section { border-radius:12px; box-shadow:none }
  .actions,.period,.axis,.detail,.range,.step { display:flex; align-items:center }
  .actions,.detail,.row { gap:12px; flex-wrap:wrap }
  .period { gap:2px; padding:3px; border:1px solid var(--line); border-radius:9px }
  .period button,.step button { min-height:34px; background:transparent; color:var(--muted); padding:0 10px; font-size:12px; border-radius:6px }
  .period button:hover:enabled,.step button:hover:enabled { color:var(--ink); background:var(--paper) }
  .period button[aria-pressed=true] { background:var(--ink); color:var(--paper) }
  .figures { display:grid; grid-template-columns:repeat(4,minmax(0,1fr)); margin:22px 0 26px; padding:20px 0; border-block:1px solid var(--line); color:var(--muted); font-size:12px; line-height:1.35 }
  .figures div { padding:0 clamp(10px,1.5vw,24px); border-left:1px solid var(--line) }
  .figures div:first-child { padding-left:0; border:none }
  .figures strong { display:block; color:var(--ink); font-size:clamp(24px,2.6vw,36px); letter-spacing:-.045em; font-weight:620; margin:6px 0 4px }
  h3 { font-size:16px }
  .overflow+h3 { margin-top:28px; border-top:1px solid var(--line); padding-top:24px }
  .chart { display:flex; height:clamp(150px,18vw,208px); gap:clamp(1px,.22vw,4px); margin-top:22px; border-bottom:1px solid var(--line); background:repeating-linear-gradient(to top,transparent 0 calc(25% - 1px),var(--line) calc(25% - 1px) 25%) }
  .chart button { min-width:0; flex:1; padding:0; align-items:end; background:transparent; border-radius:0 }
  .chart button:hover:enabled,.chart button[aria-pressed=true] { background:var(--selected) }
  .chart button:focus-visible { outline:2px solid var(--ink); z-index:1 }
  .chart span { background:var(--chart); width:100%; max-width:60px; min-height:2px; border-radius:3px 3px 0 0 }
  .chart button[aria-pressed=true] span { background:var(--accent) }
  .chart .missing span { background:var(--line); min-height:1px }
  .axis { justify-content:space-between; gap:6px; font-size:11px; color:var(--muted); margin:8px 0 18px }
  .detail { gap:12px 24px; padding-top:12px; border-top:1px solid var(--line); font-size:13px }
  .detail span { color:var(--muted) }
  .step { gap:4px }
  .step button { border:1px solid var(--line); padding:0 7px }
  .step strong { min-width:11ch; text-align:center }
  .stat { display:flex; align-items:center; justify-content:space-between; font-size:13px; padding:10px 0; gap:14px; border-bottom:1px solid var(--line); color:var(--muted) }
  .columns h2 { margin-bottom:10px }
  .range { gap:8px; justify-content:end }
  meter { height:5px; width:56px; appearance:none; border:none; background:var(--paper) }
  meter::-webkit-meter-bar { height:5px; background:var(--paper); border:0 }
  meter::-webkit-meter-optimum-value { background:var(--ink) }
  meter::-moz-meter-bar { background:var(--ink) }
  select { max-width:100%; width:auto; margin:0 }
  .overflow { overflow:auto; max-height:420px; scrollbar-width:thin }
  table { width:100%; border-collapse:separate; border-spacing:0; font-size:13px }
  td,th { text-align:right; border-bottom:1px solid var(--line); padding:11px 12px; white-space:nowrap }
  th { position:sticky; top:0; background:var(--surface); z-index:1 }
  th:first-child { text-align:left; left:0; top:auto; border-right:1px solid var(--line); white-space:normal; max-width:160px; min-width:85px; overflow-wrap:anywhere }
  .input-shape th:first-child { min-width:106px; max-width:160px }
  thead th { background:var(--paper); font-size:12px; white-space:normal; line-height:1.3; min-width:72px; vertical-align:bottom; overflow-wrap:normal }
  thead th:first-child { top:0; z-index:2 }
  tbody tr:hover { background:var(--hover) }
  .correct { background:var(--success-bg); color:var(--green); font-weight:650 }
  .wrong { background:var(--danger-bg); color:var(--danger); font-weight:650 }
  .change { font-weight:650 }
  @media(max-width:920px){
    .figures { grid-template-columns:repeat(2,minmax(0,1fr)); gap:20px 0 }
    .figures div:nth-child(odd) { border:none; padding-left:0 }
  }
  @media(max-width:560px){
    .figures { font-size:11px }
    .period button { padding:0 7px; min-height:40px }
    .detail { display:grid; gap:8px }
    .step { justify-content:space-between }
    .step button { min-height:44px; width:44px }
    .chart { gap:1px }
    td,th { padding:10px 8px }
    th:first-child { max-width:102px }
    .axis { font-size:10px }
  }
</style>
