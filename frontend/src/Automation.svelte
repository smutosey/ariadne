<script lang="ts">
  import { t, language } from './i18n'
  import SettingsYaml from './SettingsYaml.svelte'
  import {onMount} from 'svelte'
  import {api} from './workspace'
  let {project,admin}: {project:string,admin:boolean}=$props()
  type Plan={cron:string,timezone:string,enabled:boolean,revision:number,next:string[],runs:{actor:string,source:string,status:string,at:string}[]}
  type Index={mode:'training'|'schedule'|'events'|'hybrid',events_available:boolean,snapshot:null|{total:number,model:string,at:string,changed:number,removed:number}}
  let kind=$state('index'), plan=$state<Plan>(), index=$state<Index>(), busy=$state(false), message=$state('')
  let mode=$state('daily'), time=$state('03:00'), day=$state(1)
  let url=$derived('projects/'+project+'/schedules/'+kind)
  let idx=$derived('projects/'+project+'/index')
  const zones=['UTC',...Intl.supportedValuesOf('timeZone')]
  function parse(cron:string){
    const m=/^(\d+) (\d+) \* \* (\*|[0-6])$/.exec(cron)
    if(!m){mode='advanced';return}
    mode=m[3]==='*'?'daily':'weekly'
    day=mode==='weekly'?Number(m[3]):1
    time=m[2].padStart(2,'0')+':'+m[1].padStart(2,'0')
  }
  const problem=$derived(!plan?'':!plan.timezone.trim()?'Choose a time zone.':
    mode==='advanced' && plan.cron.trim().split(/\s+/).length!==5 ? 'Use five cron fields for minute, hour, day of month, month and day of week.' :
    mode!=='advanced' && !time ? 'Enter a local run time.' : '')
  function expression(){
    const [hour,minute]=time.split(':').map(Number)
    return mode==='advanced'?plan?.cron:[minute,hour,'*','*',mode==='weekly'?day:'*'].join(' ')
  }
  let saved=$state(''), editingYaml=$state(false)
  const schedule=$derived({cron:expression()??'',timezone:plan?.timezone.trim()??'',enabled:plan?.enabled??false})
  const dirty=$derived(!!plan&&saved!==JSON.stringify(schedule))
  function fromYaml(v:typeof schedule){
    if(plan){Object.assign(plan,v);parse(v.cron);plan.next=[];message=''}
  }
  function leave(){
    return !(dirty||editingYaml)||confirm($t('Discard unsaved settings?'))
  }
  async function action(op:string,selected?:string){
    if(busy || (problem && (op==='save'||op==='preview')))return
    busy=true;message=''
    try{
      if(op==='load'&&admin){
        plan=undefined
        plan=await api<Plan>(url)
        parse(plan.cron);saved=JSON.stringify(schedule);editingYaml=false
      }else if(op==='index'&&index&&selected){
        index=await api<Index>(idx,{mode:selected},'PUT');if(plan){plan=await api<Plan>(url);parse(plan.cron);saved=JSON.stringify(schedule);editingYaml=false}
      }else if(plan){
        const body={cron:expression(),timezone:plan.timezone.trim()}
        if(op==='save'){
          plan=await api<Plan>(url,{...body,revision:plan.revision,enabled:plan.enabled},'PUT')
          saved=JSON.stringify(schedule);message='Schedule saved.'
        }else if(op==='preview'){
          plan.next=(await api<Plan>(url+'/preview',body)).next
        }else{
          plan.runs=(await api<Plan>(op==='run'?url+'/run':url,op==='run'?{}:undefined)).runs
          if(op==='run')message='Run requested. The schedule has not changed.'
        }
      }
      if(kind==='index')index=await api<Index>(idx)
    }catch(e){message=(e as Error).message}finally{busy=false}
  }
  onMount(()=>{
    void action('load')
    const timer=setInterval(()=>{if(plan?.runs.some(r=>['queued','running'].includes(r.status)))void action('refresh')},2000)
    return ()=>clearInterval(timer)
  })
  const weekdays = ['Sunday','Monday','Tuesday','Wednesday','Thursday','Friday','Saturday']
</script>
<section data-settings-dirty={dirty||editingYaml}>
  {#if admin}
  <div class="line task"><h2><span class="step-number" aria-hidden="true">1</span> {$t("Task")}</h2>
    <select aria-label={$t('Task')} disabled={busy} value={kind} onchange={e=>{if(!leave()){e.currentTarget.value=kind;return}kind=e.currentTarget.value;void action('load')}}>
      <option value="index">{$t("Search index")}</option><option value="train">{$t("Model training")}</option>
    </select>
  </div>
  {:else}
    <h2>{$t('Search index')}</h2>
    <p>{$t('You can change the index mode. Only a system administrator can schedule or run jobs.')}</p>
  {/if}
  {#if message}<p role="status">{$t(message)}</p>{/if}
  {#if plan || !admin}
    {#if kind==='index' && index}
      <p>{#if index.snapshot}{index.snapshot.total} {$t('issues')} · {index.snapshot.model} · {index.snapshot.changed} {$t('updated')} · {index.snapshot.removed} {$t('removed')} · {new Date(index.snapshot.at).toLocaleString($language)}{:else}{$t('No index snapshot yet.')}{/if}</p>
      <label>{$t('Index update mode')}
        <select disabled={busy} value={index.mode} onchange={e=>{const select=e.currentTarget, next=select.value;select.value=index!.mode;if(leave())void action('index',next)}}>
          <option value="hybrid">{$t('Events and reconciliation')}</option>
          <option value="events">{$t('Events only')}</option>
          <option value="schedule">{$t('Schedule only')}</option>
          <option value="training">{$t('Model activation only')}</option>
        </select>
      </label>
      <small>{$t('Index mode changes take effect immediately. Save the schedule separately.')}</small>
      {#if index.mode==='training'}<p>{$t('Keep the current snapshot until the model changes.')}</p>
      {:else if index.mode==='events'}<p>{$t('Follow issue changes without scheduled reconciliation.')}</p>
      {:else if index.mode==='hybrid'}<p>{$t('Apply events and reconcile during intake cycles.')}</p>
      {:else if plan && !plan.enabled}<p>{$t('Enable a schedule below to refresh automatically.')}</p>{/if}
      {#if !index.events_available && (index.mode==='events'||index.mode==='hybrid')}
        <p role="status">{$t('Webhooks are disabled. Event updates are unavailable.')}</p>
      {/if}
    {:else if kind==='train'}<p>{$t("Scheduled training follows the activation mode in Models.")}</p>{/if}
    {#if plan}
    {#if kind==='train'||index?.mode==='schedule'||index?.mode==='hybrid'}
    <fieldset disabled={busy} oninput={()=>{if(plan)plan.next=[]}} onchange={()=>{if(plan)plan.next=[]}}>
      <legend><span class="step-number" aria-hidden="true">2</span> {$t("Schedule")}</legend>
      <label>{$t("Repeat")}<select bind:value={mode} onchange={()=>{if(plan)plan.cron=expression()??''}}><option value="daily">{$t("Daily")}</option><option value="weekly">{$t("Weekly")}</option><option value="advanced">{$t("Custom cron")}</option></select></label>
      {#if mode==='advanced'}<label>{$t("Cron expression")}<input maxlength="128" bind:value={plan.cron} placeholder="0 3 * * *"/></label>
        {#if !problem}<small>{$t('Use five cron fields for minute, hour, day of month, month and day of week.')}</small>{/if}
      {:else}
        {#if mode==='weekly'}<label>{$t("Day")}<select bind:value={day}>{#each weekdays as name,i}<option value={i}>{$t(name)}</option>{/each}</select></label>{/if}
        <label>{$t("Local time")}<input type="time" bind:value={time}/></label>
      {/if}
      <label>{$t("Time zone")}<input list="zones" placeholder="Asia/Novosibirsk" bind:value={plan.timezone}/></label>
      <datalist id="zones">{#each zones as z}<option value={z}></option>{/each}</datalist>
    </fieldset>
    <label class="line"><input type="checkbox" disabled={busy} bind:checked={plan.enabled}/> {$t("Enable scheduled runs")}</label>
    {#if problem}<p role="alert">{$t(problem)}</p>{/if}
    <SettingsYaml {project} {kind} {busy} value={schedule} apply={fromYaml} bind:dirty={editingYaml}/>
    <h3><span class="step-number" aria-hidden="true">3</span> {$t("Check upcoming runs")}</h3>
    <p class="step-hint">{$t("Preview the next runs in your time zone. Enable and save the schedule to run automatically.")}</p>
    <div class="line"><button class="link" disabled={busy||!!problem||editingYaml} onclick={()=>action('preview')}>{$t("Preview")}</button>
      <button disabled={busy||!!problem||editingYaml} onclick={()=>action('save')}>{$t("Save schedule")}</button></div>
    {#if plan.next.length}<p>{$t('Upcoming times in {zone}',{zone:plan.timezone})}</p><ol>{#each plan.next as date}<li>{date.replace('T',' ')}</li>{/each}</ol>{/if}
    {/if}
    <hr/>
    <div class="line history"><h3><span class="step-number" aria-hidden="true">{kind==='train'||index?.mode==='schedule'||index?.mode==='hybrid'?4:2}</span> {$t("Recent runs")}</h3><button class="manual" disabled={busy||(kind==='index'&&index?.mode==='training')} onclick={()=>action('run')}>{$t("Run now")}</button><button class="link" disabled={busy} onclick={()=>action('refresh')}>{$t("Refresh")}</button></div>
    {#each plan.runs as run}
      <div class="run"><time datetime={run.at}>{new Date(run.at).toLocaleString($language)}</time><span>{$t(run.source)} · {run.actor}</span><strong>{$t(run.status)}</strong></div>
    {:else}<p>{$t("No runs recorded.")}</p>{/each}
    {/if}
  {/if}
</section>
<style>
  fieldset{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(185px,100%),1fr));gap:16px;border:0;padding:0;min-width:0;margin:22px 0}
  .line{flex-wrap:wrap;margin:15px 0} .line select{width:auto;margin:0} input[type=checkbox]{width:auto;margin:0;accent-color:var(--accent)}
  hr{border:0;border-top:1px solid var(--line);margin:26px 0}
  .run{display:flex;flex-wrap:wrap;justify-content:space-between;gap:12px;border-top:1px solid var(--line);padding:12px 0;font-size:14px}
  ol{font-variant-numeric:tabular-nums;line-height:1.75}

  section{container-type:inline-size}
  section .task{align-items:center;justify-content:space-between;margin-top:0;padding-bottom:15px;border-bottom:1px solid var(--line)}
  .task h2,.history h3{margin:0}
  section>h3{margin-top:22px}
  .task select{max-width:100%}
  legend{font-weight:630;font-size:16px;padding:0 12px 0 0}
  fieldset{padding-top:18px;border-top:1px solid var(--line)}
  fieldset small{grid-column:1/-1;order:2}
  label.line{cursor:pointer}
  small{display:block;color:var(--muted);line-height:1.5;margin:6px 0;font-size:13px}
  .history h3{margin-inline-end:auto}
  section .history{align-items:center}
  .history .manual{background:var(--surface);border:1px solid var(--line);color:var(--ink)}
  .history .manual:hover:enabled{background:var(--paper)}
  .run{display:grid;grid-template-columns:minmax(0,1fr) minmax(0,1.3fr) auto;overflow-wrap:anywhere}
  .run time,.run span{color:var(--muted);font-size:13px}
  .run time,ol{font-variant-numeric:tabular-nums}
  ol{display:flex;gap:8px 18px;flex-wrap:wrap;list-style:none;padding:0;font:13px/1.5 var(--mono)}
  ol li{border:0}
  @container(max-width:560px){
    .history h3,.task select{width:100%}
    .run{grid-template-columns:minmax(0,1fr) auto;gap:6px}
    .run span{grid-row:2}
  }

</style>
