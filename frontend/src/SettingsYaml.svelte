<script lang="ts" generics="T">
  import {api} from './workspace'
  import {t} from './i18n'
  let {project,kind,value,apply,dirty=$bindable(false),busy=false}:{project:string,kind:string,value:T,apply:(v:T)=>void,dirty?:boolean,busy?:boolean}=$props()
  let text=$state(''),original=$state(''),snapshot=$state(''),pending=$state(false),error=$state('')
  const stale=$derived(!!snapshot&&snapshot!==JSON.stringify(value))
  function update(v:string){text=v;dirty=text!==original}
  async function convert(render:boolean){
    if(pending||busy)return
    if(render&&dirty&&!confirm($t('Discard your YAML edits?')))return
    const before=JSON.stringify(value)
    pending=true;error=''
    try{
      const data=await api<{settings:T,yaml:string}>('projects/'+project+'/settings/'+kind+'/yaml',render?{settings:value}:{yaml:text})
      if(before!==JSON.stringify(value))throw Error('Settings changed. Refresh and try again.')
      if(!render)apply(data.settings)
      snapshot=JSON.stringify(value)
      original=data.yaml;update(original)
    }catch(e){error=(e as Error).message}finally{pending=false}
  }
</script>
<details data-settings-dirty={dirty}>
  <summary>YAML {#if dirty}<small>{$t('Unsaved edits')}</small>{/if}</summary>
  <p>{$t('Review or paste YAML here. Apply it to the form, then save the form to persist changes.')}</p>
  <button type="button" class="link" disabled={busy||pending} onclick={()=>convert(true)}>{$t('Load from form')}</button>
  <label>{$t('Settings YAML')}<textarea maxlength="65536" rows="9" spellcheck="false" disabled={pending||busy||stale} value={text} oninput={e=>update(e.currentTarget.value)}></textarea></label>
  {#if stale}<small>{$t('Settings changed. Refresh and try again.')}</small>{/if}
  {#if error}<p role="alert">{$t(error)}</p>{/if}
  <div class="commands">
  <button type="button" disabled={!dirty||!text.trim()||busy||pending||stale} onclick={()=>convert(false)}>{$t('Apply to form')}</button>
  {#if dirty}<button type="button" class="link" disabled={pending} onclick={()=>update(original)}>{$t('Discard YAML edits')}</button>{/if}
  </div>
</details>
<style>


  details{margin:6px 0;min-width:0;border-block:1px solid var(--line);font-size:14px}
  summary{cursor:pointer;font-weight:620;padding:14px 0}
  summary small{color:var(--warning);margin-left:10px}
  textarea{width:100%;font:13px/1.6 var(--mono);resize:vertical;min-height:150px;tab-size:2}
  label{margin:10px 0}
  .commands{display:flex;align-items:center;gap:10px;flex-wrap:wrap;margin:14px 0}
  [role=alert]{color:var(--danger)}

</style>
