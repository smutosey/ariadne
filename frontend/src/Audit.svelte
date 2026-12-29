<script lang="ts">
  import { t } from './i18n'
  import {onMount} from 'svelte'
  import {api} from './workspace'

  let {project}: {project: string} = $props()
  type Entry = {at:string, category:string, action:string, actor:string, details:Record<string,unknown>}
  const sections:Record<string,string> = {
    issue_type:'Issue type',features:'Input fields',class_fields:'Class fields',routes:'Routes',route_metadata:'Route descriptions',
    aliases:'Route aliases',new_classes:'New classes',training_jql:'Training JQL',rules:'Rules',
    search:'Related issues',write_enabled:'Write permission'
  }
  type Page = {entries:Entry[], before:string|null, days:number|null}
  let query=$state(''), category=$state(''), from=$state(''), to=$state('')
  let page=$state<Page>(), busy=$state(false), error=$state(''), applied=$state('')
  const filters=$derived(new URLSearchParams({q:query.trim(),category,from,to}).toString())
  function clear(){
    query=category=from=to=''
    void load()
  }
  function read(params:string,before:string|null=null) {
    return api<Page>('projects/'+encodeURIComponent(project)+'/audit?'+params+(before?'&before='+before:''))
  }
  async function load(append=false) {
    if(busy)return
    const params=filters
    busy=true
    error=''
    try {
      const next=await read(params,append?page?.before:null)
      page=append&&page?{...next,entries:[...page.entries,...next.entries]}:next
      applied=params
    }catch(e){error=(e as Error).message}
    finally{busy=false}
  }
  async function download() {
    busy=true
    error=''
    try {
      const entries:Entry[]=[]
      let before:string|null=null
      do {
        const batch:Page=await read(applied,before)
        entries.push(...batch.entries)
        before=batch.before
      } while(before)
      const link=document.createElement('a')
      link.href=URL.createObjectURL(new Blob([JSON.stringify(entries,null,2)],{type:'application/json'}))
      link.download=project+'-audit.json'
      link.click()
      setTimeout(()=>URL.revokeObjectURL(link.href),1000)
    }catch(e){error=(e as Error).message}
    finally{busy=false}
  }
  onMount(()=>{void load()})
</script>
<section>
  <div class="row"><h2>{$t("Audit history")}</h2>
    <button disabled={busy||!page?.entries.length||applied!==filters} onclick={download}>{$t("Export filtered JSON")}</button>
  </div>
  {#if page}<p>{project} · {page.days?$t('Retention in days')+' · '+page.days:$t('No scheduled deletion')} · {$t('Dates in UTC')}</p>{/if}
  <form onsubmit={e=>{e.preventDefault();void load()}}>
    <label>{$t("Search")}<input type="search" maxlength="120" placeholder={$t('Actor, event or issue ID')} bind:value={query}/></label>
    <label>{$t("Category")}<select bind:value={category}>
      <option value="">{$t("All categories")}</option>
      {#each ['access','model','settings','issue','job','index'] as item}<option value={item}>{$t(item)}</option>{/each}
    </select></label>
    <label>{$t("From")}<input type="date" max={to||undefined} bind:value={from}/></label>
    <label>{$t("Through")}<input type="date" min={from||undefined} bind:value={to}/></label>
    <div class="actions">
      {#if query||category||from||to}<button type="button" class="link" disabled={busy} onclick={clear}>{$t('Clear filters')}</button>{/if}
      <button disabled={busy}>{busy?$t('Working…'):$t('Apply filters')}</button>
    </div>
  </form>
  {#if from && to && from>to}<p role="alert">{$t('End date must be on or after the start date.')}</p>
  {:else if page && applied!==filters && !busy && !error}<p role="status">{$t('Apply filters to refresh the list and enable export.')}</p>{/if}
  {#if error}<p role="alert">{$t(error)}</p>{/if}
  {#if page && applied===filters}
    {#if page.entries.length}
      <div class="audit-columns" aria-hidden="true"><span>{$t('Time (UTC)')}</span><span>{$t('Event')}</span><span>{$t('Actor')}</span><span>{$t('Category')}</span></div>
    {/if}
    {#key applied}
    {#each page.entries as event}
      <details>
        <summary><time datetime={event.at}>{new Date(event.at).toISOString().slice(0,19).replace('T',' ')}</time>
          <strong>{event.action}</strong><span>{event.actor}</span><span>{$t(event.category)}</span></summary>
        {#if event.action==='save' && Array.isArray(event.details.changed_sections)}
          <p>{$t('Revision')} {event.details.revision} ·
            {#if event.details.changed_sections.length}
              {$t('Changed sections')} — {event.details.changed_sections.map(k=>$t(sections[k]??k)).join(', ')}
            {:else}
              {$t('No profile changes')}
            {/if}
          </p>
        {:else}
          <pre>{JSON.stringify(event.details,null,2)}</pre>
        {/if}
      </details>
    {:else}
      <p class="empty-audit" role="status">{$t(query||category||from||to?'No matching events.':'No events recorded for this project yet.')}</p>
    {/each}
    {/key}
    {#if page.before}<button disabled={busy} onclick={()=>load(true)}>{$t("Load older events")}</button>{/if}
  {/if}
</section>
<style>
  section{container-type:inline-size;overflow-wrap:anywhere}
  form{display:grid;grid-template-columns:1.55fr 1fr 1fr 1fr;gap:12px;align-items:end;margin:18px 0 12px}
  label,input,select{min-width:0;max-width:100%}
  input,select{width:100%;font-size:13px}
  .actions{display:flex;align-items:center;justify-content:flex-end;gap:10px;grid-column:1/-1;flex-wrap:wrap}
  .actions button,.row button{min-height:36px}
  .audit-columns,summary{display:grid;grid-template-columns:12px 1.15fr 1fr 1fr .75fr;align-items:center;gap:12px;padding:12px 6px}
  .audit-columns:before{content:''}
  .audit-columns,time,summary span{color:var(--muted);font-size:12px}
  .audit-columns{font-weight:600;padding-block:8px}
  details,.empty-audit{border-top:1px solid var(--line)}
  .empty-audit,details p{padding:14px 0}
  summary{cursor:pointer;list-style:none;font-size:13px}
  summary::-webkit-details-marker{display:none}
  summary:before{content:'';width:6px;height:6px;border-right:1.5px solid var(--muted);border-bottom:1.5px solid var(--muted);transform:rotate(-45deg)}
  details[open] summary:before{transform:rotate(45deg);border-color:var(--accent)}
  summary:hover,details[open] summary{background:var(--paper)}
  summary:focus-visible{outline:2px solid var(--accent);outline-offset:-2px}
  time{font-variant-numeric:tabular-nums}
  pre{white-space:pre-wrap;overflow-wrap:anywhere;padding:12px 16px;border-left:2px solid var(--accent);font:12px/1.6 var(--mono);margin:0 0 12px}
  @container(max-width:800px){
    form{grid-template-columns:repeat(2,minmax(0,1fr))}
    .audit-columns{display:none}
    summary{grid-template-columns:12px 1.25fr 1fr;gap:4px 10px}
    summary span:first-of-type{grid-column:2}
  }
  @container(max-width:430px){
    form{grid-template-columns:minmax(0,1fr)}
    summary{grid-template-columns:12px minmax(0,1fr)}
    summary>*{grid-column:2}
    summary strong{grid-row:1}
    .actions{justify-content:flex-start}
  }
</style>
