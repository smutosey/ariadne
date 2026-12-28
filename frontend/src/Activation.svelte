<script lang="ts">
  import { untrack } from 'svelte'
  import { t } from './i18n'
  import type { Project } from './workspace'
  let { project, admin, busy, save }:{
    project:Project, admin:boolean, busy:boolean, save:(value:Project['activation'])=>void
  }=$props()
  const current=untrack(()=>project.activation)
  let mode=$state(current?'auto':'manual')
  let model=$state(current?.model ?? 'Char TF-IDF')
  let samples=$state<number|undefined>(current?.min_samples)
  let support=$state<number|undefined>(current?.min_train_per_route)
  let accuracy=$state<number|undefined>(current?.min_accuracy)
  let f1=$state<number|undefined>(current?.min_macro_f1)
  const e=$derived(project.evaluation)
  const reasons:Record<string,string>={
    passed:'Candidate activated automatically.',
    training_support:'A route has too few training examples.',
    samples:'Too few validation examples.',
    accuracy:'Accuracy below minimum.',
    macro_f1:'Macro F1 below minimum.',
    manual:'This training request requires manual approval.',
    invalid:'Validation metrics missing or invalid.'
  }
  function submit(e:SubmitEvent){
    e.preventDefault()
    if(mode==='manual')save(null)
    else if(samples && accuracy && f1)save({model,min_train_per_route:support,min_samples:samples,min_accuracy:accuracy,min_macro_f1:f1})
  }
</script>

<section class="promotion">
  <div class="summary">
    <h3>{$t('Model activation')}</h3>
    <span class={{enabled:!!project.activation}}>{project.activation ? $t('Automatic')+' · '+project.activation.model : $t('Manual')}</span>
  </div>
  {#if e}
    <p role="status">{$t(reasons[e.result])}
      {#if e.smallest_train!=null} · {$t('Smallest training class')} {e.smallest_train}{/if}
      {#if e.n!=null && e.accuracy!=null && e.macro_f1!=null}
        · n = {e.n} · {$t('Accuracy')} {e.accuracy.toFixed(3)} · Macro F1 {e.macro_f1.toFixed(3)}
      {/if}
    </p>
  {/if}
  {#if admin && project.model}
    <form onsubmit={submit}>
      <label>{$t('Activation mode')}
        <select bind:value={mode} disabled={busy}>
          <option value="manual">{$t('Manual')}</option>
          <option value="auto">{$t('Automatic')}</option>
        </select>
      </label>
      {#if mode==='auto'}
        <label>{$t('Target model')}
          <select bind:value={model} disabled={busy}><option>Char TF-IDF</option><option>Word TF-IDF</option></select>
        </label>
        <label>{$t('Minimum samples (validation)')}<input type="number" min="1" max="4294967295" required bind:value={samples}/></label>
        <label>{$t('Training minimum per route (optional)')}<input type="number" min="1" max="4294967295" bind:value={support}/></label>
        <label>{$t('Minimum accuracy')}<input type="number" min="0" max="1" step="any" required bind:value={accuracy}/></label>
        <label>{$t('Minimum macro F1')}<input type="number" min="0" max="1" step="any" required bind:value={f1}/></label>
      {/if}
      <button disabled={busy || (mode==='auto' && (!accuracy||!f1||!samples)) || (mode==='manual'&&!current)}>{$t('Save activation mode')}</button>
    </form>
    {#if mode==='auto'}
      {#if accuracy===0 || f1===0}<small role="alert">{$t('Accuracy and macro F1 must both be greater than zero.')}</small>{/if}
      <p>{$t('All validation thresholds must pass. Enter scores above 0 and up to 1. Only admin and scheduled training can activate automatically. Routing permissions stay unchanged.')}</p>
      <p>{$t('Rollback, manual activation or saving the profile restores manual mode.')}</p>
    {/if}
  {:else if !project.model}
    <p>{$t('Activate the first model manually.')}</p>
  {/if}
</section>

<style>
  .summary{display:flex;align-items:center;gap:12px;flex-wrap:wrap}
  .enabled{font-weight:650}
  form{display:flex;flex-wrap:wrap;gap:12px;align-items:end;margin-top:12px}
  form label{display:grid;gap:6px;flex:1 1 155px;min-width:0}
  form :is(input,select){min-width:0;width:100%;background:var(--field)}
  form button{white-space:normal;max-width:100%}
  .promotion p{margin:10px 0 0;font-size:13px;line-height:1.55}
  .promotion { margin:20px 0; padding:18px 0; border:0; border-block:1px solid var(--line); border-radius:0; box-shadow:none; background:none }
  .summary h3 { font-size:16px; letter-spacing:-.02em }
  .summary span { color:var(--muted); font-size:13px }
  .summary span.enabled { color:var(--green) }
  .summary span::before { content:""; display:inline-block; width:6px; height:6px; background:currentColor; border-radius:50%; margin:0 6px 2px 0 }
  form :is(input,select) { margin-top:0 }
  form button { min-height:44px }
  @media(max-width:560px){form button { width:100% }}
</style>
