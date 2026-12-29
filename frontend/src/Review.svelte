<script lang="ts">
  import { t, language } from './i18n'
  import {onMount} from 'svelte'
  import {api,routeLabel,type Project} from './workspace'
  let {project,path,admin,initialIssue}:{project:Project,path:string,admin:boolean,initialIssue?:string}=$props()
  type Change={id:number,reasons:string[],issue:string,route:string,status:string,actor:string,reviewer:string|null,at:string}
  type Policy={revision:number,mode:'all'|'selective'|'off',threshold:number,high_confidence:boolean,repeated:boolean}
  let policy=$state<Policy>(),draft=$state<Policy>()
  let saved=$state(false)
  const reasons:Record<string,string>={all:'Review all',auto:'Automatically accepted',repeated:'Prior correction',high_confidence:'Confident prediction changed'}
  function setPolicy(value:Policy){
    policy=value
    draft={...value}
  }
  const needsThreshold=$derived(draft?.mode==='selective' && draft.high_confidence)
  const policyProblem=$derived(draft?.mode==='selective' && !draft.high_confidence && !draft.repeated ? 'Select at least one review condition.' :
    needsThreshold && draft && !(draft.threshold>=0 && draft.threshold<=1) ? 'Enter a confidence threshold from 0 to 1.' : '')
  async function save(){
    if(!draft||busy||policyProblem)return
    if(draft.mode!=='all'&&!confirm($t('Allow automatic approval of new feedback under these settings? Existing pending changes still require a decision.')))return
    busy=true;message='';saved=false
    try{
      const threshold=needsThreshold?draft.threshold:policy!.threshold
      setPolicy(await api<Policy>(path+'/feedback/policy',{...draft,threshold,confirm_auto:draft.mode!=='all'},'PUT'))
      saved=true
    }catch(e){message=(e as Error).message}finally{busy=false}
  }
  type Entry={issue:string,decision:string|null,route:string|null}
  let history=$state<Change[]>([]), inbox=$state<Entry[]>([]), issue=$state(''), route=$state(''), message=$state(''), busy=$state(false)
  const pending=$derived(history.filter(c=>c.status==='pending'))
  const selected=$derived(inbox.find(row=>row.issue===issue))
  const waiting=$derived(pending.find(c=>c.issue===issue))
  let submitted=$state(false), onlyPending=$state(false)
  async function load(id?:number,accept?:boolean){
    if(busy)return
    busy=true;message=''
    try{
      if(id===0){
        if(!selected?.decision||waiting||!route)return
        await api(path+'/feedback',{issue,route,revision:project.revision})
        submitted=true
        route=''
      }
      else if(id)await api(path+'/feedback/'+id,{accept})
      if(!id && id!==0){setPolicy(await api<Policy>(path+'/feedback/policy'));saved=false}
      const [changes,items]=await Promise.all([api<{items:Change[]}>(path+'/feedback'),api<{items:Entry[]}>(path+'/inbox')])
      history=changes.items;inbox=items.items
      if(!issue)issue=initialIssue||inbox.find(row=>row.decision==='review')?.issue||inbox[0]?.issue||''
      if(!selected||waiting)route=''
    }catch(e){message=(e as Error).message}finally{busy=false}
  }
  onMount(()=>{void load()})
</script>
<section>
  <div class="line"><h2>{$t("Routing feedback")}</h2><button class="link" disabled={busy} onclick={()=>load()}>{$t("Refresh")}</button></div>
  <p>{inbox.length} {$t('incoming')} · {inbox.filter(r=>r.decision==='suggest').length} {$t('suggested')} · {inbox.filter(r=>r.decision==='review').length} {$t('for review')} · {pending.length} {$t("pending changes")}</p>
  <p>{$t("Changes stay local. Approved labels apply only when the resolved issue enters the training split.")}</p>
  {#if message}<p role="alert">{$t(message)}</p>{/if}
  {#if admin && draft && policy}
    <details class="review-policy">
      <summary>{$t('Review policy')} · {$t(policy.mode==='all'?'Review all':policy.mode==='selective'?'Review selected changes':'Automatic approval')}</summary>
      <label>{$t('New feedback')}
        <select bind:value={draft.mode} disabled={busy} onchange={()=>saved=false}>
          <option value="all">{$t('Review all')}</option>
          <option value="selective">{$t('Review selected changes')}</option>
          <option value="off">{$t('Automatic approval')}</option>
        </select>
      </label>
      {#if draft.mode==='selective'}
        <p>{$t('Matching any enabled condition sends the change to review. Other changes are accepted automatically.')}</p>
        <label class="inline"><input type="checkbox" disabled={busy} bind:checked={draft.high_confidence} onchange={()=>saved=false}/>{$t('Confident prediction changed')}</label>
        {#if draft.high_confidence}
          <label>{$t('Minimum confidence (0–1)')}<input type="number" disabled={busy} min="0" max="1" step="any" bind:value={draft.threshold} oninput={()=>saved=false}/></label>
          <small>{$t('An unscored prediction does not trigger this condition.')}</small>
        {/if}
        <label class="inline"><input type="checkbox" disabled={busy} bind:checked={draft.repeated} onchange={()=>saved=false}/>{$t('Prior correction')}</label>
        <small>{$t('Includes prior submissions for the same issue, even rejected ones.')}</small>
      {:else if draft.mode==='off'}
        <p>{$t('All new corrections will be accepted without review.')}</p>
      {/if}
      {#if policyProblem}<p role="alert">{$t(policyProblem)}</p>{/if}
      <div class="line">
        <button disabled={busy||!!policyProblem} onclick={save}>{$t('Save review policy')}</button>
        {#if saved}<small role="status">{$t('Review policy saved.')}</small>{/if}
      </div>
    </details>
  {/if}
  {#if policy && policy.mode!=='all'}<p>{$t('Submitted corrections may be accepted automatically.')}</p>{/if}
  {#if !inbox.length && !busy && !message}
    <p class="no-data" role="status">{$t('No decisions yet. Refresh once new issues arrive.')}</p>
  {/if}
  <div class="fields">
    <label>{$t("Issue")}<select disabled={busy||!inbox.length} bind:value={issue} onchange={()=>{route='';submitted=false}}>
      {#if issue&&!selected}<option value={issue} disabled>{issue}</option>{/if}
      {#each inbox as row}<option value={row.issue}>{row.issue}</option>{/each}
    </select></label>
    <label>{$t("Original route")}<input readonly value={selected ? selected.route ? routeLabel(project.profile,selected.route) : $t(selected.decision==='review'?'Human review':'Pending') : '—'}/></label>
    <label>{$t("Proposed route")}<select disabled={busy||!selected?.decision||!!waiting} bind:value={route} onchange={()=>submitted=false}><option value="">{$t("Select a route")}</option>{#each Object.keys(project.profile.routes) as k}<option value={k}>{routeLabel(project.profile,k)}</option>{/each}</select></label>
  </div>
  {#if issue&&!selected}
    <p role="alert">{$t('This issue is missing from the inbox. Refresh or choose another issue.')}</p>
  {:else if selected&&!selected.decision}
    <p role="status">{$t('Wait for the first decision before submitting a correction.')}</p>
  {/if}
  <button disabled={busy||!selected?.decision||!route||!!waiting} onclick={()=>load(0)}>{$t(policy?.mode==='all'?'Submit for review':'Submit correction')}</button>
  <small>{$t('Feedback stays in Ariadne. Jira is unchanged.')}</small>
  {#if submitted||waiting}
    <p class="receipt" role="status">
      {#if submitted}{$t('Correction saved in Ariadne.')}{/if}
      {#if waiting}{$t('A correction is awaiting review.')} <strong>{issue} → {routeLabel(project.profile,waiting.route)}</strong>{/if}
    </p>
  {/if}
  <div class="row history">
    <h3>{$t("Change history")}</h3>
    <label class="inline"><input type="checkbox" bind:checked={onlyPending}/>{$t('Pending only')} · {pending.length}</label>
  </div>
  {#each onlyPending?pending:history as c (c.id)}
    <div class="record"><strong>{c.issue} → {routeLabel(project.profile,c.route)}</strong>
      <span>{c.actor} · {new Date(c.at).toLocaleString($language)}</span>
      <span><b class={['decision-state',c.status]}>{$t(c.status)}</b> {c.reviewer??''}
        <small>{c.reasons.map(reason=>$t(reasons[reason]??reason)).join(' · ')}</small>
      </span>
      {#if admin && c.status==='pending'}
        <button disabled={busy} onclick={()=>load(c.id,true)}>{$t("Accept")}</button>
        <button class="link" disabled={busy} onclick={()=>load(c.id,false)}>{$t("Reject")}</button>
      {/if}
    </div>
  {:else}<p class="no-data" role="status">{$t(onlyPending?'No corrections await review.':'No changes yet.')}</p>{/each}
</section>
<style>
  .review-policy{padding:12px 0;border-block:1px solid var(--line);font-size:13px}
  summary{cursor:pointer;font-weight:600;overflow-wrap:anywhere}
  .review-policy label{max-width:28rem;margin-top:14px}
  .review-policy .line{margin:16px 0 0;flex-wrap:wrap}
  .review-policy select{max-width:100%}
  small{display:block;color:var(--muted);margin:5px 0}
  .fields{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(150px,100%),1fr));gap:16px;margin:18px 0}
  .record{display:grid;grid-template-columns:1fr 1.15fr 1fr auto auto;align-items:center;gap:12px;border-top:1px solid var(--line);padding:10px 0;font-size:13px}
  .record strong{font:600 13px var(--mono)}
  .record span{font-size:12px}
  .record button{min-height:36px}
  .decision-state{font-size:13px;font-weight:600}
  .decision-state.pending{color:var(--warning)}
  .decision-state.accepted{color:var(--green)}
  .decision-state.rejected{color:var(--danger)}
  .history{margin:28px 0 12px}
  .no-data{padding:16px 0;border-top:1px solid var(--line)}
  summary:focus-visible{outline:2px solid var(--accent);outline-offset:3px}
  span{flex:1;min-width:120px;color:var(--muted)}
  h3{margin:0}
  .receipt{padding:12px;background:var(--paper);border-left:3px solid var(--accent)}
  .receipt strong{display:block;margin-top:4px}
  .line{flex-wrap:wrap}
  .fields label,.record>*{min-width:0;max-width:100%}
  section{overflow-wrap:anywhere;container-type:inline-size}
  @container(max-width:730px){
    .fields{grid-template-columns:1fr}
    .record{display:flex;flex-wrap:wrap;gap:6px 12px}
    .record strong,.record span{flex-basis:100%}
  }
  .fields select,.review-policy select{min-width:0;width:100%}
</style>
