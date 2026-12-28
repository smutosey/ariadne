<script lang="ts">
  import { t } from './i18n'
  import { api, ApiError } from './workspace'
  let { project }:{project:string}=$props()
  type Row={key:string,summary:string,created:number,route:string,split:string}
  type Labels={revision:number,snapshot:string,stale:boolean,issues:Row[],pairs:Record<string,string[]>}
  let data=$state<Labels>()
  let key=$state('')
  let busy=$state(false)
  let dirty=$state(false)
  let message=$state('')
  const path=$derived('projects/'+encodeURIComponent(project)+'/relevance')
  const queries=$derived(data?.issues.filter(i=>i.split==='validation')??[])
  const query=$derived(queries.find(i=>i.key===key))
  const candidates=$derived(data?.issues.filter(i=>query && i.split==='train' && i.created<query.created && i.route===query.route)??[])
  const links=$derived(Object.values(data?.pairs??{}))
  async function load(){
    if(busy || (dirty && !confirm($t('Discard unsaved labels?'))))return
    busy=true
    message=''
    try{
      data=await api<Labels>(path)
      key=queries[0]?.key??''
      dirty=false
    }catch(e){ message=e instanceof Error?e.message:'Request failed.' }
    finally{ busy=false }
  }
  function mark(id:string,selected:boolean){
    if(!data)return
    const values=new Set(data.pairs[key]??[])
    if(selected)values.add(id)
    else values.delete(id)
    if(values.size)data.pairs[key]=[...values]
    else delete data.pairs[key]
    dirty=true
    message=''
  }
  async function save(){
    if(!data || busy)return
    busy=true
    try{
      const {revision,snapshot,pairs}=data
      const result=await api<{revision:number}>(path,{revision,snapshot,pairs},'PUT')
      data.revision=result.revision
      data.stale=dirty=false
      message='Saved. Train a new candidate to use these labels.'
    }catch(e){
      message=e instanceof ApiError && e.status===409 ? 'Data changed. Refresh before editing.' : e instanceof Error ? e.message : 'Request failed.'
    }finally{busy=false}
  }
</script>

<details class="relevance" ontoggle={e=>{if(e.currentTarget.open && !data)void load()}}>
  <summary>{$t('Label related issues')}</summary>
  <p>{$t('Select useful earlier examples for each validation issue. Matching routes alone do not prove relevance.')}</p>
  {#if data}
    {#if data.stale}<p role="alert">{$t('History changed. Previous links are excluded. Review the new split.')}</p>{/if}
    <label>{$t('Validation issue')}
      <select bind:value={key} disabled={busy||!queries.length}>
        {#if !queries.length}<option value="">{$t('No validation issues available')}</option>{/if}
        {#each queries as row}
          <option value={row.key}>{row.key} · {row.summary}</option>
        {/each}
      </select>
    </label>
    {#if query}
      <p><strong>{query.route}</strong> · {query.summary}</p>
      <div class="examples">
        {#each candidates as row (row.key)}
          <label class={{marked:data.pairs[key]?.includes(row.key)}}><input type="checkbox" disabled={busy} checked={data.pairs[key]?.includes(row.key)??false}
            onchange={e=>mark(row.key,e.currentTarget.checked)}/>
            <strong>{row.key}</strong><span>{row.summary}</span></label>
        {:else}
          <p>{$t('No earlier training issues for this route.')}</p>
        {/each}
      </div>
    {/if}
    <p>{$t('Positive pairs {pairs} · Labeled validation issues {labeled} of {total}',{pairs:links.flat().length,labeled:links.length,total:queries.length})}</p>
    <small>{$t('Calibration needs at least four pairs across two validation issues.')}</small>
  {/if}
  {#if message}<p role="status">{$t(message)}</p>{/if}
  <div class="actions">
    <button disabled={busy||!dirty} onclick={save}>{$t('Save labels')}</button>
    <button class="link" disabled={busy} onclick={load}>{$t('Refresh')}</button>
  </div>
</details>
<style>
  .relevance{min-width:0;padding:1.15rem;border:1px solid var(--line,var(--line));overflow-wrap:anywhere}
  summary{cursor:pointer;font-weight:650}
  select{display:block;width:100%;min-width:0;max-width:100%;margin-top:.45rem;text-overflow:ellipsis}
  .examples{max-height:17rem;overflow:auto}
  .examples label{gap:.65rem;cursor:pointer}
  .examples input{width:auto;flex:none}
  .actions{display:flex;flex-wrap:wrap;gap:.75rem;margin-top:1rem}
  .relevance { border-radius:12px; box-shadow:none; background:var(--surface) }
  summary { line-height:1.45; padding-block:3px }
  .examples { border-block:1px solid var(--line); scrollbar-width:thin }
  .examples label { display:grid; grid-template-columns:18px auto minmax(0,1fr); align-items:start; padding:12px 8px; font-size:13px; line-height:1.5; font-weight:450 }
  .examples label+label { border-top:1px solid var(--line) }
  .examples label:hover { background:var(--paper) }
  .examples label.marked { background:var(--selected) }
  .examples input { width:16px; height:16px; margin:2px 0 0; accent-color:var(--accent) }
  .examples strong { white-space:normal; font-weight:630 }
  @media(max-width:600px){
    .examples label { grid-template-columns:18px minmax(0,1fr); row-gap:4px }
    .examples span { grid-column:2 }
  }
</style>
