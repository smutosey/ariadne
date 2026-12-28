<script lang="ts">
  import { ChartNoAxesCombined } from '@lucide/svelte'
  import { t } from './i18n'
  import type { Project } from './workspace'

  let { project }:{project:Project}=$props()
  let chosen=$state(0)
  const reports=$derived(project.candidate && project.active_report
    ? [...project.models,project.active_report] : project.models)
  const selected=$derived(chosen<reports.length?chosen:0)
  const baseline=$derived(project.active_report)
  const different=$derived(project.candidate && baseline && (
    baseline.dataset_id !== reports[0].dataset_id || baseline.labels_revision !== reports[0].labels_revision
  ))
  const current=$derived(reports[selected])
  const audit=$derived(current.data_quality)
  const signals:Record<string,string>={duplicate:'Duplicate text',conflict:'Same text, different routes',similar:'Similar text, different routes',semantic:'Semantic match across routes',ambiguous:'Ambiguous wording'}
  const quality=$derived(current.quality)
  const calibration=$derived(current.calibration)
  const recommendations=$derived(quality?.recommendations)
  const ratio=(n?:number|null)=>n==null?'—':(100*n).toFixed(1)+'%'
  const cutoff=(n:number)=>n.toFixed(3)
  const source:Record<string,string>={project:'Project',class:'Route',validation:'Validation',fallback:'Fallback'}
  const status:Record<string,string>={
    validation_only:'Validation only',insufficient:'Too few predictions',
    below_target:'Below target',candidate:'Candidate for review'
  }
  function label(i:number,active:string,candidate:string) {
    const model=reports[i]
    if (project.candidate) return model.name+' · '+(i===project.models.length?active:candidate)
    return model.name+(model.name===project.model?' · '+active:'')
  }
</script>

<section class="quality">
  <div class="row">
    <h2><ChartNoAxesCombined/>{$t('Model quality')}</h2>
    <label>{$t('Inspect report')}
      <select value={selected} onchange={e=>chosen=Number(e.currentTarget.value)}>
        {#each reports as _, i}
          <option value={i}>{label(i,$t('Active'),$t('Candidate'))}</option>
        {/each}
      </select>
    </label>
  </div>
  {#if audit}
    <h3>{$t('Pre-training scan')} · {$t('Dataset version')} {audit.version}</h3>
    <dl class="counts">
      <div><dt>{$t('Issues')}</dt><dd>{audit.total}</dd></div>
      <div><dt>{$t('Flagged')}</dt><dd>{audit.flagged}</dd></div>
      <div><dt>{$t('Reviewed')}</dt><dd>{audit.reviewed}</dd></div>
      <div><dt>{$t('Quarantined')}</dt><dd>{audit.quarantined}</dd></div>
    </dl>
    <p>{$t('Word similarity threshold')} {ratio(audit.lexical_threshold)}{#if audit.semantic} · {$t('E5 similarity threshold')} {ratio(audit.semantic_threshold)}{/if}</p>
    {#each Object.entries(audit.counts) as [key,value]}
      {#if value}<p class="support">{$t(signals[key]??key)} <strong>{value}</strong></p>{/if}
    {/each}
  {/if}
  {#if different}
    <p class="flash review">{$t('Data or label versions differ between runs. Use this comparison as a guide only.')}</p>
  {:else}
    <p>{$t('Validation scores describe the training run. Coverage measures how often the model suggested a route.')}</p>
  {/if}
  <div class="scroll">
    <table aria-label={$t('Model comparison')}>
      <thead><tr>
        <th>{$t('Model')}</th><th>{$t('Examples')}</th><th>Macro F1</th><th>{$t('Accuracy')}</th>
        <th>{$t('Coverage')}</th><th>{$t('Accepted precision')}</th><th>{$t('Hit rate')}</th>
      </tr></thead>
      <tbody>
        {#each reports as m,i}
          <tr class={{chosen:selected===i}}>
            <th scope="row"><button class="inspect" aria-pressed={selected===i} onclick={()=>chosen=i}>{label(i,$t('Active'),$t('Candidate'))}</button></th>
            <td>{m.n??m.routable??'—'}</td>
            {#each [m.macro_f1,m.accuracy,m.coverage,m.precision_accepted,m.quality?.recommendations?.hit_rate] as value}
              <td><span class="value">{ratio(value)}
                {#if value!=null}<span class="baseline" aria-hidden="true"><span style:width={ratio(value)}></span></span>{/if}
              </span></td>
            {/each}
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
  <p class="note">{$t('Accuracy uses routable examples. Rust models are scored before the review threshold. Qwen deferrals count as errors. Coverage and accepted precision reflect final suggestions.')}</p>
  {#if current.mean_prompt_tokens!=null || current.p95_ms!=null}
    <p class="support">
      {#if current.mean_prompt_tokens!=null}{$t('Mean prompt tokens')} <strong>{current.mean_prompt_tokens.toFixed(1)}</strong> · {/if}
      {#if current.max_prompt_tokens!=null}{$t('Peak prompt tokens')} <strong>{current.max_prompt_tokens}</strong> · {/if}
      {#if current.mean_ms!=null}{$t('Mean latency')} <strong>{current.mean_ms.toFixed(1)} {$t('ms')}</strong> · {/if}
      {#if current.p95_ms!=null}{$t('P95 latency')} <strong>{current.p95_ms} {$t('ms')}</strong>{/if}
    </p>
  {/if}
  {#if quality}
    <h3>{$t('Routing by class')}</h3>
    {#if quality.classes.some(c=>c.training!=null)}
      <p class="support">{$t('No training examples')} <strong>{quality.classes.filter(c=>c.training===0).length}</strong> · {$t('One training example')} <strong>{quality.classes.filter(c=>c.training===1).length}</strong> · {$t('No validation examples')} <strong>{quality.classes.filter(c=>!c.support).length}</strong></p>
      {#if current.qwen_neighbors}<p>{$t('Similar examples per request')} · {current.qwen_neighbors}. {$t('Training rows count the full training split before the prompt limit.')}</p>{/if}
      {#if current.qwen_per_route}<p>{$t('Qwen example limit per route')} · {current.qwen_per_route}. {$t('Training rows count the full training split before the prompt limit.')}</p>{/if}
    {/if}
    <p>{$t('Advisory only. A candidate needs an independent test with at least {min} predictions and a 95% Wilson lower bound of {bound} or higher. Routing permissions stay unchanged.',{min:quality.min_predictions,bound:ratio(quality.min_lower_bound)})}</p>
    <div class="scroll">
      <table class="classes" aria-label={$t('Routing by class')}>
        <thead><tr>
          {#each ['Route','Training rows','Actual','Predicted','Correct','Precision','Recall','Lower bound','Assessment'] as heading}
            <th>{$t(heading)}</th>
          {/each}
        </tr></thead>
        <tbody>
          {#each quality.classes as item}
            <tr>
              <th scope="row">{item.id}</th>
              <td><span class={{sparse:item.training!=null && item.training<=1}}>{item.training??'—'}</span></td><td>{item.support}</td><td>{item.predicted}</td><td>{item.correct}</td>
              <td>{ratio(item.precision)}</td><td>{ratio(item.recall)}</td><td>{ratio(item.wilson_lower)}</td>
              <td><span class="assessment">{$t(status[item.status]??'Unavailable')}</span></td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
    <h3>{$t('Recommendations after filtering')}</h3>
    {#if recommendations?.judged}
      <dl>
        <div><dt>{$t('Judged queries')}</dt><dd>{recommendations.judged}</dd></div>
        <div><dt>{$t('Result limit')}</dt><dd>{recommendations.limit}</dd></div>
        <div><dt>{$t('Hit rate')}</dt><dd>{ratio(recommendations.hit_rate)}</dd></div>
        <div><dt>{$t('Recall')}</dt><dd>{ratio(recommendations.recall)}</dd></div>
        <div><dt>{$t('Mean reciprocal rank')}</dt><dd>{recommendations.mrr?.toFixed(3)??'—'}</dd></div>
      </dl>
    {:else}
      <p>{$t(recommendations?'No judged queries in this split.':'No recommendation evaluation for this model.')}</p>
    {/if}
  {:else}
    <p class="missing">{$t('Train a new candidate for class and recommendation metrics.')}</p>
  {/if}
  {#if calibration && current.cutoffs}
    <h3>{$t('Similarity cutoffs')}</h3>
    <p>{$t('Validation includes {pairs} labeled pairs across {queries} queries. Calibration requires {minPairs} pairs across at least {minQueries} queries.',
      {pairs:calibration.pairs,queries:calibration.queries,minPairs:calibration.min_pairs,minQueries:calibration.min_queries})}</p>
    <div class="scroll">
      <table class="cutoffs" aria-label={$t('Similarity cutoffs')}>
        <thead><tr><th>{$t('Route')}</th><th>{$t('Normal cutoff')}</th><th>{$t('Raised cutoff')}</th></tr></thead>
        <tbody>
          {#each current.cutoffs as row}
            <tr><th scope="row">{row.id}</th>
              <td><small>{$t(source[row.normal_source]??'Unavailable')}</small>{cutoff(row.normal)}</td>
              <td><small>{$t(source[row.raised_source]??'Unavailable')}</small>{cutoff(row.raised)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</section>

<style>
  .quality { margin-top:18px; font-variant-numeric:tabular-nums; min-width:0; border-radius:12px; box-shadow:none }
  .quality .row { justify-content:space-between; margin-bottom:16px; flex-wrap:wrap }
  label { width:min(100%,310px) }
  h3 { font-size:16px; margin:26px 0 10px; letter-spacing:-.3px }
  .support { border-inline-start:2px solid var(--line); padding-inline-start:12px; line-height:1.55 }
  .sparse { font-weight:650; color:var(--danger) }
  .assessment, small { font-size:12px; color:var(--muted); font-weight:550 }
  small { margin-right:12px }
  dl { display:grid; grid-template-columns:repeat(auto-fit,minmax(min(126px,100%),1fr)); gap:16px; border-block:1px solid var(--line); padding-block:14px }
  dt { color:var(--muted); font-size:12px }
  dd { margin:5px 0 0; font-size:22px; font-weight:625; letter-spacing:-.035em }
  .counts { grid-template-columns:repeat(4,minmax(0,1fr)) }
  .note,.missing { margin-top:16px; max-width:90ch }
  .scroll { max-height:430px; overflow:auto }
  table { width:100%; border-collapse:separate; border-spacing:0; font-size:13px }
  th,td { text-align:right; padding:11px 12px; vertical-align:middle; white-space:nowrap; border-bottom:1px solid var(--line) }
  th:first-child { position:sticky; left:0; text-align:left; background:var(--surface); z-index:1; white-space:normal; overflow-wrap:anywhere; min-width:110px; max-width:210px; border-right:1px solid var(--line) }
  thead th { position:sticky; top:0; z-index:2; background:var(--paper); white-space:normal; vertical-align:bottom; min-width:82px; font-size:12px; line-height:1.35; overflow-wrap:normal }
  thead th:first-child { background:var(--paper); z-index:3 }
  .chosen,.chosen th { background:var(--selected) }
  .chosen th { box-shadow:inset 3px 0 var(--accent) }
  .inspect { background:none; color:var(--ink); padding:0; font-size:13px; white-space:normal; text-align:left; min-height:32px; justify-content:start; width:100%; overflow-wrap:anywhere }
  .inspect:hover:enabled { color:var(--accent); background:none; text-decoration:underline; text-underline-offset:3px }
  .value { display:inline-grid; min-width:6ch; gap:5px }
  .baseline { height:3px; background:var(--line) }
  .baseline span { display:block; height:100%; background:var(--chart) }
  .chosen .baseline span { background:var(--accent) }
  @media(max-width:600px){
    .counts { grid-template-columns:repeat(2,minmax(0,1fr)) }
    th,td { padding:9px 8px }
    th:first-child { min-width:88px; max-width:120px }
    .inspect { min-height:44px }
  }
</style>
