<script lang="ts">
  import Pooling from './Pooling.svelte'
  import { onMount } from 'svelte'
  import { FlaskConical, ArrowRight } from '@lucide/svelte'
  import { t, language } from './i18n'
  import { api, type Project, type Tuning } from './workspace'
  import type { QwenStats } from './api'
  type Score=QwenStats & {quality?:{min_predictions:number,min_lower_bound:number,classes:{id:string,predicted:number,wilson_lower:number|null,status:string}[]},name:string,n:number,accuracy:number|null,macro_f1:number|null,coverage:number|null,
    precision_accepted:number|null,judged:number|null,recall_at_3:number|null,recommendations:{mrr:number|null}|null}
  type Report={split:'test'|'validation',dataset_id:string,artifact:string,active?:string,tuning?:Tuning,
    labels_revision:number,train?:number,models:Score[],duplicates?:number,skipped?:number,through?:string}
  type Run={revision:number,at:string,report:Report}
  let {project,path,canTrain,busy,train,sources}:{
    sources:string[],project:Project,path:string,canTrain:boolean,busy:boolean,train:(options:Tuning)=>void
  }=$props()
  let rows=$state<Run[]>([])
  let advanced=$state(false),df=$state(1),quantile=$state(0.5),hybrid=$state(false)
  let loading=$state(true),error=$state(''),selected=$state(0),model=$state('')
  const report=$derived(rows[selected]?.report)
  const choices=$derived(project.models.filter(m=>m.name.endsWith('TF-IDF')))
  const paired=$derived(project.model?.endsWith('TF-IDF') && project.candidate && choices.length>0)
  const pct=(n:number|null|undefined)=>n==null?'—':(100*n).toFixed(1)+'%'
  const status:Record<string,string>={insufficient:'Too few predictions',candidate:'Candidate for review',below_target:'Below target'}
  const stamp=(r:Run)=>new Date(r.at).toLocaleString($language)
  function reuse(v:Tuning){
    df=v.min_df;quantile=v.quantile;hybrid=v.hybrid;advanced=true
  }
  async function load(compare=false){
    loading=true
    error=''
    try{
      if(compare)await api(path+'/experiments',{revision:project.revision,model})
      const result=await api<{runs:Run[]}>(path+'/experiments')
      rows=result.runs??[]
      selected=0
      if(!model)model=choices.at(-1)?.name??''
    }catch(e){error=e instanceof Error?e.message:'Request failed.'}
    finally{loading=false}
  }
  async function exportSft(){
    if(!confirm($t('Download synthetic prompts and labels for local training? Keep this file private.')))return
    loading=true;error=''
    try{
      const data=await api(path+'/experiments/sft',{revision:project.revision})
      const link=document.createElement('a')
      link.href=URL.createObjectURL(new Blob([JSON.stringify(data)],{type:'application/json'}))
      link.download=project.profile.project+'.json'
      link.click()
      setTimeout(()=>URL.revokeObjectURL(link.href),1000)
    }catch(e){error=e instanceof Error?e.message:'Request failed.'}
    finally{loading=false}
  }
  onMount(()=>{void load()})
</script>
<section class="experiments">
  <div class="top">
    <h2><FlaskConical size={18}/>{$t('Experiments')}</h2>
    <button class="link" disabled={loading||busy} onclick={()=>load()}>{$t('Refresh')}</button>
  </div>
  {#if canTrain}
    <div class="controls">
      <label>{$t('Training settings')}
        <select bind:value={advanced} disabled={busy||loading}>
          <option value={false}>{$t('Default settings')}</option>
          <option value={true}>{$t('Advanced settings')}</option>
        </select>
      </label>
      {#if !advanced}<p>{$t('Train models uses the standard settings. Open advanced settings to run a custom CPU experiment.')}</p>{/if}
    </div>
    {#if advanced}
      <form onsubmit={e=>{e.preventDefault();train({min_df:df,quantile,hybrid})}}>
        <div class="controls">
          <label>{$t('Minimum document frequency')}<input type="number" min="1" max="1000" required bind:value={df}/></label>
          <label>{$t('Confidence quantile')}<input type="number" min="0" max="1" step="any" required bind:value={quantile}/></label>
          <label class="hybrid"><input type="checkbox" bind:checked={hybrid}/>{$t("Hybrid TF-IDF")}</label>
          <button disabled={busy||loading}>{$t('Train candidate')}</button>
        </div>
        <p>{$t('Rare terms are removed before training. A higher quantile can send more cases to review. Hybrid combines words and character trigrams.')}</p>
        <p>{$t('Replaces the pending candidate. Custom runs require manual activation and skip Qwen.')}</p>
      </form>
    {/if}
    {#if sources.length && advanced && ['STD','LAB'].includes(project.profile.project)}
      <button class="link" disabled={busy||loading} onclick={exportSft}>{$t('Export Qwen training data')}</button>
      <p>{$t('Local JSON for the LoRA trainer. Downloading does not train a model.')}</p>
    {/if}
    {#if sources.length && advanced}
      {#key df+'-'+quantile}
        <Pooling {project} {path} busy={busy||loading||!Number.isInteger(df)||df<1||df>1000||!(quantile>=0&&quantile<=1)} projects={sources} tuning={{min_df:df,quantile,hybrid:false}}/>
      {/key}
    {/if}
    {#if paired}
      <div class="controls pair">
        <strong>{project.model}</strong><ArrowRight size={16}/>
        <label>{$t('Challenger')}
          <select bind:value={model}>{#each choices as c}<option value={c.name}>{c.name}</option>{/each}</select>
        </label>
        <button disabled={busy||loading||!model} onclick={()=>load(true)}>{$t('Compare on new issues')}</button>
      </div>
      <p>{$t('Uses distinct resolved issues created after both datasets. Neither model is retrained. This does not change routing.')}</p>
    {:else}
      <p>{$t('For a paired test, activate a TF-IDF model and train a second candidate without activating it.')}</p>
    {/if}
  {/if}
  {#if error}<p role="alert">{$t(error)}</p>{/if}
  {#if report}
    <div class="controls history">
      <label>{$t('Run history')}
        <select bind:value={selected} disabled={loading}>
          {#each rows as r,i}
            <option value={i}>{stamp(r)} · r{r.revision} · {r.report.split==='test'?$t('Paired test'):$t('Validation')}</option>
          {/each}
        </select>
      </label>
      {#if canTrain && report.tuning}
        <button class="link" disabled={busy} onclick={()=>report?.tuning&&reuse(report.tuning)}>{$t('Reuse TF-IDF settings')}</button>
      {/if}
    </div>
    <p class="meta"><strong>{report.split==='test'?$t('Paired test'):$t('Validation')}</strong> · n = {report.models[0]?.n} · {$t('Dataset')} <code title={report.dataset_id}>{report.dataset_id.slice(0,12)}</code> · {$t('Labels')} r{report.labels_revision}</p>
    {#if report.tuning}
      <p>{$t('Minimum document frequency')} {report.tuning.min_df} · {$t('Confidence quantile')} {report.tuning.quantile} {report.tuning.hybrid?'· '+$t('Hybrid TF-IDF'):''}</p>
    {:else if report.through}
      <p>{$t('After')} {new Date(report.through).toLocaleString($language)} · {$t('Duplicates excluded')} {report.duplicates} · {$t('Judgments excluded')} {report.skipped}</p>
    {/if}
    <div class="scores">
      {#each report.models as m,i}
        <article>
          {#if report.split==='test'}<small>{i===0?$t('Active'):$t('Candidate')} · {(i===0?report.active:report.artifact)?.slice(0,10)}</small>{/if}
          <strong>{m.name}</strong>
          {#if m.hybrid_threshold!=null}
            <small>{$t('Threshold')} · {Number((m.hybrid_threshold*100).toPrecision(15))}%</small>
            <small>{$t('Qwen calls')} · {m.qwen_calls??'—'} / {m.n}</small>
          {/if}
          {#if m.qwen_neighbors}<small>{$t('Similar examples per request')} · {m.qwen_neighbors}</small>{/if}
          {#if m.qwen_per_route}<small>{$t('Qwen example limit per route')} · {m.qwen_per_route}</small>{/if}
          <dl>
            <dt>{$t('Accuracy')}</dt><dd>{pct(m.accuracy)}</dd>
            <dt>Macro F1</dt><dd>{pct(m.macro_f1)}</dd>
            <dt>{$t('Coverage')}</dt><dd>{pct(m.coverage)}</dd>
            <dt>{$t('Accepted precision')}</dt><dd>{pct(m.precision_accepted)}</dd>
            <dt>{$t('Judged queries')}</dt><dd>{m.judged??'—'}</dd>
            <dt>Hit@3</dt><dd>{pct(m.recall_at_3)}</dd>
            {#if m.mean_prompt_tokens!=null}<dt>{$t('Mean prompt tokens')}</dt><dd>{m.mean_prompt_tokens.toFixed(1)}</dd>{/if}
            {#if m.max_prompt_tokens!=null}<dt>{$t('Peak prompt tokens')}</dt><dd>{m.max_prompt_tokens}</dd>{/if}
            {#if m.mean_ms!=null}<dt>{$t('Mean latency')}</dt><dd>{m.mean_ms.toFixed(1)} {$t('ms')}</dd>{/if}
            {#if m.p95_ms!=null}<dt>{$t('P95 latency')}</dt><dd>{m.p95_ms} {$t('ms')}</dd>{/if}
            <dt>MRR</dt><dd>{m.recommendations?.mrr?.toFixed(3)??'—'}</dd>
          </dl>
          {#if m.quality}
            <details>
              <summary>{$t('Route evidence')}</summary>
              <p>{$t('Advisory only. Minimum predictions {n}, minimum Wilson lower bound {bound}.',{n:m.quality.min_predictions,bound:pct(m.quality.min_lower_bound)})}</p>
              {#each m.quality.classes as c}
                <p><strong>{c.id}</strong> · n = {c.predicted} · {pct(c.wilson_lower)}<br/>{$t(status[c.status])}</p>
              {/each}
            </details>
          {/if}
        </article>
      {/each}
    </div>
    <p>{$t('A dash means no measurement. A validation score alone does not establish an improvement.')}</p>
  {:else if !loading}<p>{$t('New runs will appear here after training.')}</p>{/if}
</section>
<style>
  .experiments{min-width:0}
  .top,.controls{display:flex;align-items:center;gap:12px;flex-wrap:wrap}
  .top{justify-content:space-between}
  .controls{margin:14px 0}
  .controls label{display:grid;gap:6px;min-width:0;max-width:100%;flex:1 1 190px}
  .controls label.hybrid{display:flex;align-items:center}
  .hybrid input{width:auto}
  .controls :is(select,input){min-width:0;max-width:100%}
  .controls button{white-space:normal;max-width:100%}
  .pair,.history{border-top:1px solid var(--line);padding-top:16px}
  .experiments p{font-size:13px;margin:6px 0;line-height:1.55;flex:1 1 260px}
  .experiments p[role=alert]{color:var(--danger)}
  .scores{display:grid;margin:14px 0}
  article{display:grid;gap:9px}
  dl{display:grid;grid-template-columns:1fr auto;gap:7px;margin:0;font-size:13px}
  dd{margin:0;text-align:right;font-variant-numeric:tabular-nums}
  .experiments { border-radius:12px; box-shadow:none; font-variant-numeric:tabular-nums }
  .controls { align-items:flex-end }
  .controls :is(select,input) { margin-top:0 }
  .controls label.hybrid { min-height:44px }
  .meta { display:flex; flex-wrap:wrap; gap:5px 8px; align-items:center; color:var(--muted) }
  .scores { grid-template-columns:repeat(auto-fit,minmax(min(290px,100%),1fr)); gap:0 24px; align-items:start; border-bottom:1px solid var(--line) }
  article { padding:18px 0; border:none; border-radius:0; border-top:1px solid var(--line); background:none; min-width:0 }
  article>strong { font-size:17px; line-height:1.35; letter-spacing:-.03em }
  article small { color:var(--muted); font-weight:550; font-size:12px }
  article summary { cursor:pointer; padding:6px 0; font-size:13px; font-weight:600 }
  dl { gap:0; grid-template-columns:minmax(0,1fr) auto }
  dt,dd { padding:8px 0; border-bottom:1px solid var(--line) }
  dt { color:var(--muted) }
  dd { color:var(--ink); font-weight:600; padding-left:10px }
  dd:nth-child(2) { color:var(--accent); font-size:16px; line-height:1.2 }
  @media(max-width:600px){
    .controls label { width:100% }
    .controls button { width:100% }
    .controls label.hybrid { min-height:34px }
  }
</style>
