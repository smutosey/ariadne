<script lang="ts">
  import { t } from './i18n'
  import { api, type Project, type Tuning } from './workspace'
  let {project,path,projects,tuning,busy}:{project:Project,path:string,projects:string[],tuning:Tuning,busy:boolean}=$props()
  type Summary={accuracy:number|null,macro_f1:number|null,n:number}
  let source=$state(''),other=$state<Project>(),model=$state('Char TF-IDF')
  let mapping=$state<Record<string,string>>({})
  let result=$state<{added:number,duplicates:number,baseline:Summary,pooled:Summary}>()
  let loading=$state(false),error=$state('')
  const keys=$derived(projects.filter(k=>k!==project.profile.project))
  const pct=(n:number|null)=>n==null?'—':(n*100).toFixed(1)+'%'
  async function choose(value:string){
    source=value;mapping={};other=undefined;result=undefined;error=''
    if(!value)return
    loading=true
    try{other=await api<Project>('projects/'+source)}
    catch(e){error=e instanceof Error?e.message:'Request failed.'}
    finally{loading=false}
  }
  async function compare(){
    if(!other)return
    loading=true;result=undefined;error=''
    try{
      result=await api(path+'/experiments/pool',{revision:project.revision,source,source_revision:other.revision,
        model,tuning,mapping:Object.fromEntries(Object.entries(mapping).filter(([,v])=>v))})
    }catch(e){error=e instanceof Error?e.message:'Request failed.'}
    finally{loading=false}
  }
</script>

{#if keys.length}
  <details>
    <summary>{$t('Cross-project experiment')}</summary>
    <p>{$t('Map selected routes from another project. Only earlier, distinct training examples are added. This temporary comparison saves no model or source issues.')}</p>
    <fieldset disabled={busy||loading}>
      <label>{$t('Source project')}
        <select value={source} onchange={e=>choose(e.currentTarget.value)}>
          <option value="">—</option>
          {#each keys as key}<option>{key}</option>{/each}
        </select>
      </label>
      {#if other}
        {#each Object.keys(other.profile.routes) as route}
          <label>{source} / {route} → {project.profile.project}
            <select bind:value={mapping[route]} onchange={()=>result=undefined}>
              <option value="">{$t('Exclude')}</option>
              {#each Object.keys(project.profile.routes) as target}<option>{target}</option>{/each}
            </select>
          </label>
        {/each}
        <label>{$t('Target model')}
          <select bind:value={model} onchange={()=>result=undefined}><option>Char TF-IDF</option><option>Word TF-IDF</option></select>
        </label>
        <button disabled={!Object.values(mapping).some(Boolean)} onclick={compare}>{$t('Compare training sets')}</button>
      {/if}
    </fieldset>
    {#if error}<p role="alert">{$t(error)}</p>{/if}
    {#if result}
      <p role="status">{$t('Added examples')} {result.added} · {$t('Duplicates excluded')} {result.duplicates} · {$t('Validation')} n = {result.baseline.n}</p>
      <dl>
        <dt>{$t('Local → pooled')}</dt><dd>{$t('Accuracy')}</dd><dd>Macro F1</dd>
        <dt>{$t('Local training')}</dt><dd>{pct(result.baseline.accuracy)}</dd><dd>{pct(result.baseline.macro_f1)}</dd>
        <dt>{$t('Pooled training')}</dt><dd>{pct(result.pooled.accuracy)}</dd><dd>{pct(result.pooled.macro_f1)}</dd>
      </dl>
    {/if}
  </details>
{/if}
<style>
  summary{cursor:pointer;font-weight:600}
  p{font-size:13px;line-height:1.55}
  fieldset{display:flex;gap:12px;flex-wrap:wrap;align-items:end;min-width:0;border:none;padding:0}
  label{display:grid;min-width:0;gap:6px;max-width:100%}
  select{min-width:0;width:100%}
  button{white-space:normal;max-width:100%}
  details { margin:18px 0; border:0; border-block:1px solid var(--line); border-radius:0; padding:14px 0 }
  summary { padding:4px 0 }
  dl { display:grid; grid-template-columns:minmax(0,1.35fr) repeat(2,minmax(0,1fr)); max-width:620px; font-variant-numeric:tabular-nums }
  dt,dd { border-bottom:1px solid var(--line); margin:0; padding-block:10px; font-size:13px; font-weight:600 }
  dd { text-align:right }
  dl :nth-child(-n+3) { color:var(--muted); font-weight:500; font-size:12px }
  fieldset { margin-top:16px }
  label { flex:1 1 155px }
</style>
