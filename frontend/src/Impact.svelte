<script module lang="ts">
  type Sample={source:'observation'|'time_tracking',before_seconds:number,after_seconds:number,before_count:number,after_count:number,comparable:boolean}
  export type ImpactData={revision:number,editable:boolean,sample:Sample|null,updated_at:string|null,dispatched:number,saved_seconds:number|null}
</script>
<script lang="ts">
  import { Clock3 } from '@lucide/svelte'
  import { api, ApiError } from './workspace'
  import { t, language } from './i18n'
  let { path,data,reload }:{path:string,data:ImpactData,reload:()=>Promise<void>}=$props()
  let draft=$state<Partial<Sample>>({})
  let busy=$state(false), error=$state(''), editing=$state(false)
  const source={observation:'Direct observation',time_tracking:'Time tracking'}
  function edit(){
    draft={source:'observation',...data.sample,comparable:false}
    editing=true
    error=''
  }
  function duration(seconds:number){
    const value=Math.abs(seconds)
    const unit=value>=3600?'hour':value>=60?'minute':'second'
    return new Intl.NumberFormat($language,{style:'unit',unit,maximumFractionDigits:2}).format(seconds/(unit==='hour'?3600:unit==='minute'?60:1))
  }
  async function save(clear=false){
    if(busy || (clear && !confirm($t('Clear the project measurements?'))))return
    busy=true
    error=''
    try{
      await api(path+'/analytics/measurements',{revision:data.revision,sample:clear?null:draft},'PUT')
      editing=false
      await reload()
    }catch(e){
      error=e instanceof ApiError && e.status===409?'Data changed. Refresh before editing.':e instanceof Error?e.message:'Request failed.'
    }finally{busy=false}
  }
</script>

<section class="impact">
  <div class="row"><h2><Clock3/>{$t('Estimated staff time saved')}</h2>
    {#if data.editable && !editing}<button class="link" onclick={edit}>{$t('Edit measurements')}</button>{/if}
  </div>
  <div class="estimate">
    <strong class={{cost:(data.saved_seconds??0)<0,absent:data.saved_seconds===null}}>{data.saved_seconds===null?$t('No estimate'):duration(data.saved_seconds)}</strong>
    <div>
      {$t('Automatic transfers in this period: {count}',{count:data.dispatched})}
      {#if data.sample}
        <p>{$t(source[data.sample.source])} · {data.updated_at?.slice(0,10)} UTC</p>
      {/if}
    </div>
  </div>
  {#if data.sample}
    <div class="study">
      {#each [data.sample.before_seconds,data.sample.after_seconds] as seconds,i}
        <div>
          <span>{$t(i?'After':'Before')}</span>
          <span class="track" aria-hidden="true"><span style:width={seconds/Math.max(data.sample.before_seconds,data.sample.after_seconds,0.001)*100+'%'}></span></span>
          <b>{duration(seconds)}</b>
          <small>n = {i?data.sample.after_count:data.sample.before_count}</small>
        </div>
      {/each}
    </div>
    <p>{$t('Mean time difference multiplied by automatic transfers. A negative value means extra work.')}</p>
  {:else}
    <p>{$t('Comparable handling times are needed. Queue latency does not measure staff effort.')}</p>
  {/if}
  {#if editing}
    <form onsubmit={e=>{e.preventDefault();void save()}}>
      <label>{$t('Measurement source')}
        <select bind:value={draft.source}><option value="observation">{$t('Direct observation')}</option><option value="time_tracking">{$t('Time tracking')}</option></select>
      </label>
      <div class="pair">
        <label>{$t('Mean before (seconds)')}<input type="number" step="any" min="0.001" max="86400" required bind:value={draft.before_seconds}/></label>
        <label>{$t('Sample size before')}<input type="number" min="1" max="4294967295" required bind:value={draft.before_count}/></label>
        <label>{$t('Mean after (seconds)')}<input type="number" step="any" min="0" max="86400" required bind:value={draft.after_seconds}/></label>
        <label>{$t('Sample size after')}<input type="number" min="1" max="4294967295" required bind:value={draft.after_count}/></label>
      </div>
      <label class="inline"><input type="checkbox" required bind:checked={draft.comparable}/>{$t('Both samples represent comparable transfers and include checks and corrections.')}</label>
      <div class="row">
        <button disabled={busy}>{$t('Save measurements')}</button>
        <button class="link" type="button" disabled={busy} onclick={()=>editing=false}>{$t('Cancel')}</button>
        {#if data.sample}<button class="link" type="button" disabled={busy} onclick={()=>save(true)}>{$t('Clear measurements')}</button>{/if}
      </div>
    </form>
  {/if}
  {#if error}<p role="alert">{$t(error)}</p>{/if}
</section>
<style>
  .row,.estimate{display:flex;flex-wrap:wrap;gap:12px 24px;align-items:center}
  .estimate{margin:18px 0 12px}
  strong{font-size:clamp(22px,3vw,32px);line-height:1.2;color:var(--green);letter-spacing:-.04em}
  strong.cost{color:var(--accent)}
  .estimate div,.study,p{font-size:13px;font-variant-numeric:tabular-nums}
  p{margin:8px 0 0;color:var(--muted)}
  .study{border-block:1px solid var(--line)}
  form{margin-top:20px;display:grid;gap:15px}
  .pair{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,230px),1fr));gap:14px}
  .inline input{width:auto;margin:0}
  .impact { border-radius:12px; box-shadow:none }
  .estimate { padding:15px 0; border-top:1px solid var(--line) }
  .estimate strong.absent { font-size:18px; color:var(--muted); font-weight:550 }
  .study { display:grid; grid-template-columns:auto minmax(30px,1fr) auto auto; gap:12px 18px; padding-block:18px; max-width:760px }
  .study div { display:contents }
  .study b,.study small { text-align:right }
  .study small { color:var(--muted); font-size:12px }
  .track { height:6px; background:var(--paper); align-self:center }
  .track span { display:block; height:100%; background:var(--chart) }
  .study div:last-child .track span { background:var(--accent) }
  @media(max-width:540px){
    .study { gap:8px; grid-template-columns:1fr auto auto }
    .track { grid-column:1/-1 }
    .study b { grid-column:2 }
    .study div:first-child b,.study div:first-child small { grid-row:1 }
    .study div:last-child b,.study div:last-child small { grid-row:3 }
    .study small { grid-column:3 }
    .pair { grid-template-columns:minmax(0,1fr) }
  }
</style>
