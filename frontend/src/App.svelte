<script lang="ts">
  import { t } from './i18n'
  import Language from './Language.svelte'
  import { onMount } from 'svelte'
  import { ArrowRight, ChartNoAxesColumn, ChevronRight, CircleAlert, CornerDownRight,
    FileText, GitFork, Layers, LoaderCircle, RefreshCw, Search, Server, Ticket } from '@lucide/svelte'
  import Brand from './Brand.svelte'
  import { request, type Report, type Prediction } from './api'

  let report = $state<Report>()
  let result = $state<Prediction>()
  let summary = $state('')
  let description = $state('')
  let model = $state('')
  let example = $state(-1)
  let expected = $state<string>()
  const mismatch = $derived(Boolean(expected && result?.decision === 'suggest' && result.route?.id !== expected))
  let error = $state('')
  let busy = $state(false)

  const percent = (score: number) => (100 * score).toFixed(1) + '%'
  const message = (e: unknown) => e instanceof Error ? e.message : 'Please try again.'

  async function load() {
    error = ''
    try {
      report = await request<Report>('/api/report')
      model = report.selected
      if (report.examples.length) nextExample()
    } catch (e) {
      error = message(e)
    }
  }

  function nextExample() {
    if (!report?.examples.length || busy) return
    example = (example + 1) % report.examples.length
    const item = report.examples[example]
    summary = item.summary
    description = item.description
    expected = item.expected
    predict()
  }

  async function predict() {
    if (busy || !summary.trim() || !model) return
    result = undefined
    busy = true
    error = ''
    try {
      result = await request<Prediction>('/api/predict', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ summary, description, model }),
      })
    } catch (e) {
      error = message(e)
    } finally {
      busy = false
    }
  }

  function compare(name:string) {
    if (busy) return
    model = name
    result = undefined
    error = ''
    void predict()
  }

  function edit(event: Event) {
    if (event.type === 'input') expected = undefined
    result = undefined
    error = ''
  }
  onMount(() => { void load() })
</script>

<svelte:head><title>{$t('Routing lab')} · Ariadne</title></svelte:head>

<header class="lab-header">
  <div class="wrap bar">
    <Brand/>
    <div class="context"><Server size={15}/><span>{$t("Local lab")}</span><Language/></div>
  </div>
</header>
<main class="wrap lab">
  {#if !report}
    <h1>{$t("Routing lab")}</h1>
    {#if error}
      <p role="alert">{$t(error)}</p>
      <button onclick={load}>{$t("Retry connection")}</button>
    {:else}
      <p role="status">{$t("Loading the local model report…")}</p>
    {/if}
  {:else}
    <div class="intro">
      <div>
        <h1>{$t("Routing lab")}</h1>
        <p>{$t("Compare local models on synthetic issues. Jira stays unchanged.")}</p>
      </div>
      <div class="stats" role="group" aria-label={$t("Project")}>
        <span><b>{report.project}</b>{$t("Project")}</span>
        <span><b>{report.train}</b>{$t("Training issues")}</span>
        <span><b>{report.classes}</b>{$t("Classes")}</span>
      </div>
    </div>
    <div class="panels">
      <section>
        <div class="row heading">
          <h2><Ticket/>{$t("Issue details")}</h2>
          {#if report.examples.length}
            <button type="button" class="link" disabled={busy} onclick={nextExample}><RefreshCw size={14}/>{$t("Next example")}</button>
          {/if}
        </div>
        {#if expected}<div class="sample">{$t('Example {n} of {total} · Expected {id}', {n:example+1,total:report.examples.length,id:expected})}</div>{/if}
        <form onsubmit={(e) => { e.preventDefault(); predict() }}>
          <fieldset disabled={busy}>
            <label>{$t("Summary")}<input bind:value={summary} oninput={edit} required placeholder={$t('What went wrong?')} /></label>
            <label>{$t("Description")}<textarea bind:value={description} oninput={edit} rows="4" placeholder={$t('Add context or an error message')}></textarea></label>
            <div class="controls">
              <label>{$t("Model")}
                <select bind:value={model} onchange={edit}>
                  {#each report.models as option}
                    <option value={option.name}>{option.name}</option>
                  {/each}
                </select>
              </label>
              <button type="submit" disabled={!summary.trim() || !model || busy}>
                {#if busy}<LoaderCircle class="spin" size={17}/>{$t("Checking…")}
                {:else}{$t("Check route")} <ArrowRight size={17}/>{/if}
              </button>
            </div>
          </fieldset>
        </form>
      </section>
      <section class="outcome" aria-live="polite" aria-busy={busy}>
        <div class="row heading">
          <h2><GitFork/>{$t("Routing result")}</h2>
          {#if result}
            <span class={["badge", { mismatch, review: result.decision === 'review' }]}>{result.decision === 'review' ? $t('Human review') : $t('Suggested')}</span>
          {/if}
        </div>
        {#if error}
          <div class="empty" role="alert"><CircleAlert/>{$t(error)}</div>
        {:else if !result}
          <div class="empty"><FileText/>{busy ? $t('Checking the issue…') : $t('Check a route to see the result and similar issues.')}</div>
        {:else}
          <div class={["decision", { mismatch, review: result.decision === 'review' }]}>
            {#if result.route}
              <div class="row">
                <h3>{result.route.team}</h3>
                <span class="key">{result.route.id}</span>
              </div>
              <div class="path"><CornerDownRight size={15}/>{result.route.level1}<ChevronRight size={14}/>{result.route.level2}</div>
              <div class="meta"><Layers size={14}/>{result.route.system} · {percent(result.score)} {$t("similarity")}</div>
            {:else}
              <h3>{$t("Needs a closer look")}</h3>
              <p>{percent(result.score)} {$t("similarity")}</p>
            {/if}
            <div class="score" aria-hidden="true"><span style:width={percent(result.score)}></span></div>
            <p class="reason">{$t(result.reason.replaceAll('_', ' '))}</p>
            {#if expected}
              <p class="reference">
                {#if result.decision === 'review'}{$t("No route proposed")}
                {:else if mismatch}{$t("Route mismatch")}
                {:else}{$t("Correct route")}{/if}
                · {$t('Expected')} {expected}
              </p>
            {/if}
          </div>
          <h4><Search size={16}/>{$t("Similar issues")}</h4>
          <ul>
            {#each result.similar as match}
              <li><span class="key">{match.id}</span><span>{match.summary}</span><b>{percent(match.score)}</b></li>
            {:else}
              <li class="none">{$t("No similar issues passed the search filters.")}</li>
            {/each}
          </ul>
        {/if}
      </section>
    </div>
    <section class="metrics">
      <h2><ChartNoAxesColumn/>{$t("Model comparison")}</h2>
      <p>{$t("Validation on synthetic issues. Similarity measures the match between issues and does not predict classification accuracy.")}</p>
      <div class="scroll">
        <table aria-label={$t('Model comparison')}>
          <thead><tr><th>{$t("Model")}</th><th>Macro F1</th><th>{$t("Accuracy")}</th><th>Recall @ 3</th></tr></thead>
          <tbody>
            {#each report.models as item}
              <tr class={{ chosen: model === item.name }}>
                <th scope="row"><button class="pick-model" aria-pressed={model===item.name} title={$t('Check this issue with {model}',{model:item.name})} disabled={busy} onclick={()=>compare(item.name)}>{item.name}</button>{#if model === item.name}<span class="active">{$t("In use")}</span>{/if}</th>
                {#each [item.macro_f1, item.accuracy, item.recall_at_3] as metric}
                  <td>
                    {#if metric == null}{$t("n/a")}
                    {:else}<span class="meter" aria-hidden="true"><span style:width={percent(metric)}></span></span>{percent(metric)}{/if}
                  </td>
                {/each}
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    </section>
  {/if}
</main>

<style>
  .lab, .lab-header { overflow-wrap:anywhere; font-variant-numeric:tabular-nums }
  .lab-header .bar { min-height:64px; height:auto; padding-block:12px; flex-wrap:wrap }
  .intro { margin-block:clamp(24px,4vw,48px) 24px; align-items:end }
  .intro p { max-width:60ch }
  .stats { gap:0; flex-wrap:wrap }
  .stats span { display:grid; gap:4px; padding:2px 20px; font-size:12px }
  .stats span:first-child { padding-left:0 }
  .stats span:last-child { padding-right:0 }
  .stats span b { font-size:22px; line-height:1.15; letter-spacing:-.04em }
  .lab section { border-radius:12px; box-shadow:none }
  .panels { gap:16px }
  .heading { align-items:center; min-height:40px }
  .controls { gap:14px; align-items:end }
  .sample { padding:8px 0; border-top:1px solid var(--line); margin:0 0 10px }
  .outcome .decision { background:var(--paper); color:var(--ink); border:0; border-radius:0; padding:18px 16px; border-inline-start:3px solid var(--green) }
  .outcome .review { border-inline-start-color:var(--warning-edge) }
  .outcome .mismatch { border-inline-start-color:var(--danger) }
  .decision h3 { font-size:clamp(18px,2.1vw,25px); line-height:1.25 }
  .decision .row { flex-wrap:wrap }
  .decision .reason,.decision .path { color:var(--muted) }
  .decision .reference { border:0; margin:4px 0 0; padding:0 }
  .score { height:4px; background:var(--line); margin-block:10px 12px; overflow:hidden }
  .score span { display:block; height:100%; background:var(--green) }
  .review .score span { background:var(--warning-edge) }
  .mismatch .score span { background:var(--danger) }
  .empty { border:0; border-radius:0; border-top:1px solid var(--line); background:none; padding-inline:10%; font-size:14px }
  .outcome li { padding:13px 0; gap:12px }
  .outcome li b { font-size:13px; letter-spacing:-.01em }
  .metrics { margin:16px 0 44px }
  .metrics td,.metrics th { vertical-align:middle; white-space:normal }
  .metrics td { white-space:nowrap; font-variant-numeric:tabular-nums }
  .metrics tbody tr:last-child > * { border-bottom:none }
  .metrics .chosen { background:var(--selected) }
  .metrics .chosen th { box-shadow:inset 3px 0 var(--accent) }
  .metrics .pick-model { display:inline; min-height:32px; padding:0; text-align:left; font-size:inherit; font-weight:630; color:var(--ink); background:transparent; white-space:normal; overflow-wrap:anywhere }
  .pick-model:hover:enabled { color:var(--accent); text-decoration:underline; text-underline-offset:3px }
  .metrics .meter { height:5px; width:clamp(36px,6vw,88px) }
  .metrics .meter span { background:var(--chart) }
  .metrics .chosen .meter span { background:var(--accent) }
  @media(max-width:560px){
    .stats { width:100%; display:grid; grid-template-columns:repeat(3,minmax(0,1fr)); align-items:start }
    .stats span,.stats span+span { padding:0 8px; font-size:11px }
    .stats span b { font-size:18px }
    .panels { gap:12px }
    .controls { align-items:stretch }
    .outcome .decision { padding:14px 12px }
    .metrics td { white-space:normal }
    .metrics th,.metrics td { overflow-wrap:anywhere; line-height:1.35 }
    .metrics .pick-model { min-height:44px; width:100%; padding-left:5px }
    .metrics .active { margin-left:5px; max-width:100%; white-space:normal }
  }
</style>
