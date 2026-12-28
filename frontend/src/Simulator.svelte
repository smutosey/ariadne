<script lang="ts">
  import { onMount } from 'svelte'
  import { ArrowUpRight, CircleCheck, History, Inbox, Plus, RefreshCw, RotateCcw, Trash2 } from '@lucide/svelte'
  import { api, ApiError, type Fields } from './workspace'
  import { t } from './i18n'

  let { project, oncheck }: { project:string, oncheck:(key:string)=>void } = $props()
  type Issue = {
    key:string, version:number, summary:string, description:string, labels:string[],
    outputs:Fields|null, resolved:boolean, readable:boolean, readers:string[]
    automation:{operation:string,applied:string[],transition:'dispatch'|null,commented:boolean,comment:string|null}|null
  }
  type Delivery = 'sent'|'skipped'|'failed'
  type Event = { key:string, version:number, kind:'created'|'updated'|'deleted', delivery:Delivery }
  type State = {
    issues:Issue[], events:Event[], webhook:boolean,
    metadata:{ fields:{id:string,name:string}[], combinations:Fields[] }
  }
  const url = $derived('projects/'+encodeURIComponent(project)+'/simulator')
  let data=$state<State>()
  let busy=$state(false)
  let query=$state('')
  const visible=$derived(data?.issues.filter(item=>
    (item.key+' '+item.summary).toLowerCase().includes(query.trim().toLowerCase()))??[])
  let error=$state('')
  let status=$state('')
  let notify=$state(false)
  let selected=$state<Issue>()
  const action=$derived(selected?.automation)
  let draft=$state(form())
  const dirty=$derived(JSON.stringify(draft)!==JSON.stringify(form(selected)))
  const labels=$derived([...new Set(draft.tags.split(',').map(s=>s.trim()).filter(Boolean))])

  function form(item?:Issue) {
    const match=data?.metadata.combinations.findIndex(c=>Object.keys(c).every(k=>
      JSON.stringify(c[k])===JSON.stringify(item?.outputs?.[k])))??-1
    return {
      summary:item?.summary??'', description:item?.description??'', tags:item?.labels.join(', ')??'',
      route:item?.outputs && match===-1 ? -2 : match,
      resolved:item?.resolved??false, readable:item?.readable??true, readers:[...(item?.readers??['alice','bob'])]
    }
  }
  function select(item?:Issue) {
    selected=item
    draft=form(item)
    notify=!!data?.webhook
    error=status=''
  }
  function discard() {
    return !dirty || confirm($t('Discard changes to this simulated issue?'))
  }
  async function load(key?:string) {
    data=await api<State>(url)
    select(data.issues.find(i=>i.key===key))
  }
  async function run(task:()=>Promise<void>) {
    if (busy) return
    busy=true
    error=status=''
    try { await task() }
    catch (e) {
      error=e instanceof ApiError && e.status===409 ? 'The issue changed. Refresh before editing again.'
        : e instanceof Error ? e.message : 'Request failed.'
    } finally { busy=false }
  }
  function refresh() {
    if (discard()) void run(()=>load(selected?.key))
  }
  function submit(action:'create'|'update'|'replay'|'delete') {
    if (!data || (action!=='create' && !selected)) return
    if (action==='delete' && !confirm($t('Delete {key} from the simulator?',{key:selected!.key}))) return
    const id=selected ? {key:selected.key,version:selected.version} : {}
    const fields={
      summary:draft.summary.trim(), description:draft.description, labels,
      outputs:draft.route===-2 ? selected?.outputs : data.metadata.combinations[draft.route]??null, resolved:draft.resolved,
      readable:draft.readable, readers:draft.readers
    }
    const body={action,...id,...(action==='create'||action==='update'?fields:{}),notify:action==='replay'||notify}
    void run(async()=>{
      const result=await api<{key:string,version:number,delivery:Delivery}>(url,body)
      if(action==='create')query=''
      try { await load(action==='delete' ? undefined : result.key) }
      catch { select(); throw new Error('Action completed. Refresh to see the latest state.') }
      status=result.key+' · '+$t(action==='create'?'Issue created':action==='update'?'Issue saved':
        action==='delete'?'Issue deleted':'Creation replayed')+' · '+$t(delivery[result.delivery])
    })
  }
  const delivery={sent:'Webhook sent',skipped:'Webhook skipped',failed:'Webhook failed'}
  const kinds={created:'Created',updated:'Updated',deleted:'Deleted'}
  onMount(refresh)
</script>

<div class="simulator" aria-busy={busy}>
  <div class="row heading">
    <p>{$t('Use synthetic data only. Changes stay in the local Jira simulator.')}</p>
    <button class="link" disabled={busy} onclick={refresh}><RefreshCw size={15}/>{$t('Refresh')}</button>
  </div>
  {#if error}<div class="flash mismatch" role="alert">{$t(error)}</div>{/if}
  {#if status}<div class="flash" role="status">{status}</div>{/if}
  {#if data}
    <div class="board">
      <section class="queue">
        <h2><Inbox/>{$t('Test issues')} <small>{data.issues.length}</small></h2>
        <button class="new" disabled={busy} onclick={()=>{if(discard())select()}}><Plus size={16}/>{$t('New issue')}</button>
        {#if data.issues.length}
          <input type="search" aria-label={$t('Filter test issues')} placeholder={$t('Search by key or summary')} bind:value={query}/>
        {/if}
        <div class="items">
          {#each visible as item (item.key)}
            <button disabled={busy} aria-pressed={selected?.key===item.key}
              onclick={()=>{if(discard())select(item)}}>
              <span class="row"><strong>{item.key}</strong>
                <small class={{closed:item.resolved}}>{$t(!item.readable?'Restricted':item.resolved?'Resolved':item.automation?.transition?'Dispatched':'Open')}</small>
              </span>
              <span class="subject">{item.summary}</span>
            </button>
          {:else}
            {#if data.issues.length}
              <p>{$t('No issues match this filter.')}</p>
              <button class="link" onclick={()=>query=''}>{$t('Clear search')}</button>
            {:else}
              <p>{$t('Create an issue to test intake. Built-in examples stay read-only.')}</p>
            {/if}
          {/each}
        </div>
      </section>
      <section>
        <div class="row title">
          <h2>{selected?.key??$t('New issue')}</h2>
          {#if selected}
            <small>{project} · v{selected.version}</small>
          {:else}
            <small>{project}</small>
          {/if}
        </div>
        {#if selected && action}
          <div class="applied">
            <div class="row"><strong>{$t('Applied actions')}</strong>
              {#if action.transition}<small class="closed">{$t('Dispatched')}</small>{/if}
            </div>
            {#each action.applied as field}
              <div>{field}{#if selected.outputs?.[field]} · {[selected.outputs[field]].flat().join(', ')}{/if}</div>
            {/each}
            {#if action.commented}
              <strong>{$t('Published comment')}</strong>
              {#if action.comment}<div class="comment">{action.comment}</div>{:else}<small>{$t('Restricted')}</small>{/if}
            {/if}
          </div>
        {/if}
        <form onsubmit={e=>{e.preventDefault();submit(selected?'update':'create')}}>
          <fieldset disabled={busy}>
            <label>{$t('Summary')}<input required maxlength="512" bind:value={draft.summary}/></label>
            <label>{$t('Description')}<textarea maxlength="16000" rows="3" bind:value={draft.description}></textarea></label>
            <div class="columns">
              <label>{$t('Labels')}<input placeholder="vpn, priority" bind:value={draft.tags}/></label>
              <label>{$t('Routing fields')}
                <select bind:value={draft.route}>
                  {#if selected?.outputs && form(selected).route===-2}
                    <option value={-2}>{$t('Keep partial routing')}</option>
                  {/if}
                  <option value={-1}>{$t('Unassigned')}</option>
                  {#each data.metadata.combinations as combo,i}
                    <option value={i}>{data.metadata.fields.map(f=>[combo[f.id]].flat().join(', ')).join(' / ')}</option>
                  {/each}
                </select>
              </label>
            </div>
            <div class="row switches">
              <label class="inline"><input type="checkbox" bind:checked={draft.resolved}/>{$t('Resolved')}</label>
              <label class="inline"><input type="checkbox" bind:checked={draft.readable}/>{$t('Service access')}</label>
              <label class="inline"><input type="checkbox" disabled={!data.webhook} bind:checked={notify}/>{$t('Send webhook')}</label>
            </div>
            <div class="row readers">
              <strong>{$t('Simulated readers')}</strong>
              {#each ['alice','bob'] as reader}
                <label class="inline"><input type="checkbox" value={reader} bind:group={draft.readers}/>{reader}</label>
              {/each}
            </div>
            {#if draft.readable && !draft.readers.length}<small>{$t('Without readers, the simulator will not publish a related-issue comment.')}</small>{/if}
            {#if !draft.readable}<small>{$t('Ariadne cannot fetch this issue or find it in search.')}</small>{/if}
            {#if !data.webhook}<small>{$t('Webhooks are disabled. Use polling to test intake.')}</small>{/if}
            {#if draft.resolved && draft.route<0}<small>{$t('Choose routing fields to resolve this issue.')}</small>{/if}
            {#if labels.length>64 || labels.some(l=>l.length>128)}<small>{$t('Use up to 64 labels of 128 characters each.')}</small>{/if}
            <div class="row actions">
              {#if selected}
                <button class="link remove" type="button" onclick={()=>submit('delete')}><Trash2 size={15}/>{$t('Delete issue')}</button>
              {/if}
              <button type="submit" disabled={!draft.summary.trim() || (!!selected && !dirty) || (draft.resolved && draft.route<0) || labels.length>64 || labels.some(l=>l.length>128)}>
                <CircleCheck size={16}/>{$t(selected?'Save issue':'Create issue')}
              </button>
            </div>
          </fieldset>
        </form>
        {#if selected}
          <div class="row tools">
            <button class="link" disabled={busy||dirty||!data.webhook} onclick={()=>submit('replay')}><RotateCcw size={14}/>{$t('Replay creation')}</button>
            <button class="link" disabled={busy||dirty||!selected.readable} onclick={()=>oncheck(selected!.key)}>{$t('Check issue')}<ArrowUpRight size={15}/></button>
          </div>
        {/if}
      </section>
    </div>
    <section class="log">
      <h2><History/>{$t('Recent events')}</h2>
      {#each data.events.slice(0,12) as event}
        <div class="row event">
          <strong>{event.key} · v{event.version}</strong>
          <span>{$t(kinds[event.kind])}</span>
          <small class={{closed:event.delivery==='sent',failed:event.delivery==='failed'}}>{$t(delivery[event.delivery])}</small>
        </div>
      {:else}
        <p>{$t('Create a test issue to see its delivery history.')}</p>
      {/each}
    </section>
  {:else if busy}
    <p role="status">{$t('Loading…')}</p>
  {/if}
</div>

<style>
  .simulator { container-type:inline-size }
  .applied { display:grid; gap:6px; background:var(--success-bg); padding:14px; border-radius:10px; margin-bottom:18px; font-size:13px }
  .comment { white-space:pre-wrap; max-height:190px; overflow:auto }
  .heading { margin:0 0 14px; font-size:13px }
  .board { display:grid; grid-template-columns:minmax(230px,30%) minmax(0,1fr); align-items:start; gap:18px }
  h2 small { margin-left:auto }
  small { font-size:12px; font-weight:500; color:var(--muted); letter-spacing:0 }
  .title { margin-bottom:18px }
  .title small,strong { font:600 12px var(--mono) }
  .new { width:100%; margin:18px 0 10px; background:var(--paper); color:var(--ink) }
  .new:hover:enabled,.items button:hover:enabled { background:var(--hover) }
  .items { max-height:430px; overflow:auto; scrollbar-width:thin }
  .queue input[type=search] { margin:0 0 12px; min-height:38px; width:100%; font-size:13px }
  .items button:focus-visible { outline:2px solid var(--accent); outline-offset:-2px }
  .queue { min-width:0 }
  .items p,.log p { margin:14px 0 0 }
  .items button[aria-pressed] { display:block; width:100%; padding:11px 10px; text-align:left; color:var(--ink); background:var(--surface); border:0; border-top:1px solid var(--line); border-radius:0 }
  .items button[aria-pressed=true] { box-shadow:inset 3px 0 var(--accent); background:var(--selected) }
  .subject { display:block; font-weight:480; margin-top:4px; white-space:nowrap; overflow:hidden; text-overflow:ellipsis }
  .closed { color:var(--green) }
  .failed,.remove { color:var(--danger) }
  .simulator .inline { gap:8px; cursor:pointer }
  .switches,.readers { padding:4px 0 }
  .readers { justify-content:flex-start }
  .readers strong { font:inherit; font-size:13px; margin-right:auto }
  .actions { margin-top:4px }
  .actions button[type=submit] { margin-left:auto }
  .tools { margin-top:14px; border-top:1px solid var(--line); padding-top:12px }
  .log { margin-top:18px }
  .log .event { display:grid; grid-template-columns:1.2fr 1fr 1fr; gap:8px; padding:11px 0; font-size:13px; border-bottom:1px solid var(--line); justify-content:flex-start }
  .event small { margin-left:auto }
  .log h2 { margin-bottom:10px }
  @container(max-width:700px) {
    .board { grid-template-columns:minmax(0,1fr) }
    .items { max-height:155px }
    .queue { padding:16px }
    .heading { margin-top:0 }
  }
  .simulator .row { flex-wrap:wrap }
  .simulator fieldset,.simulator label,.simulator select { min-width:0; max-width:100% }
  @container(max-width:430px) {
    .log .event { grid-template-columns:1fr 1fr }
    .log .event small { grid-column:1/-1; margin:0 }
    .actions button[type=submit] { margin:0; width:100% }
  }
</style>
