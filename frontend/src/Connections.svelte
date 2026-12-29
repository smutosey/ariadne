<script lang="ts">
  import {onMount} from 'svelte'
  import {Plus, Cable, ShieldCheck, RefreshCw, Trash2} from '@lucide/svelte'
  import {api} from './workspace'
  import {t} from './i18n'
  type Target={url:string,credential:string,auth:string,ca:boolean,write:boolean}
  type Config={name:string,url:string,kind:string,credential:string,auth:string,mode:string,timeout:number,retries:number,custom_ca:boolean}
  type Report={ok:boolean,error?:string,projects?:{key:string,name:string}[],project?:string,permissions?:Record<string,boolean>}
  type Connection={id:string,rev:number,config:Config,report?:Report,checked?:string}
  type Registry={write_urls:string[],vault:boolean,items:Connection[],targets:Target[]}
  let data=$state<Registry>({write_urls:[],vault:false,items:[],targets:[]})
  let id=$state(''), busy=$state(false), error=$state(''), notice=$state('')
  let issue=$state(''), fields=$state(''), preview=$state(''), confirmation=$state('')
  const vault='@encrypted'
  let username=$state(''),secret=$state(''),ca=$state(''),replace=$state(false)
  let form=$state<Config>(empty())
  const current=$derived(data.items.find(i=>i.id===id))
  const address=$derived(form.url.trim().replace(/\/+$/,''))
  const matching=$derived(data.targets.filter(t=>t.url===address&&t.auth===form.auth))
  const target=$derived(matching.find(t=>t.credential===form.credential))
  const validUrl=$derived.by(()=>{
    try{
      const u=new URL(address)
      return ['https:','http:'].includes(u.protocol)&&!u.username&&!u.password&&!u.search&&!u.hash
    }catch{return false}
  })
  const manual=$derived(form.credential===vault)
  const stored=$derived(current?.config.credential===vault)
  const keeping=$derived(stored&&manual&&!replace&&current?.config.url===address&&current?.config.auth===form.auth)
  const secure=$derived(validUrl&&address.startsWith('https://'))
  const complete=$derived((form.auth==='none'||!!secret.trim())&&(form.auth!=='basic'||!!username.trim())&&(!form.custom_ca||!!ca.trim()))
  const active=$derived(!!target||(manual&&secure&&data.vault&&(keeping||complete)))
  const hasInput=$derived(!!(username||secret||ca))
  function clearCredentials(){username=secret=ca='';replace=false}
  let baseline=$state('')
  const dirty=$derived(hasInput||replace||!!baseline&&baseline!==JSON.stringify(form))
  const report=$derived(!dirty&&active?current?.report:undefined)
  const modes:Record<string,string>={read:'Read-only',dry:'Dry-run',write:'Read & Write'}
  const methods:Record<string,string>={none:'Anonymous',basic:'Basic / API token',bearer:'Bearer / PAT'}
  const permissions:Record<string,string>={BROWSE_PROJECTS:'Browse projects',EDIT_ISSUES:'Edit issues',ADD_COMMENTS:'Add comments',TRANSITION_ISSUES:'Transition issues'}
  let yaml=$state(''), original=$state(''), snapshot=$state('')
  let file=$state<HTMLInputElement>(), yamlOpen=$state(false)
  const pending=$derived(yaml!==original)
  const unsaved=$derived(dirty||pending)
  const writable=$derived(target?.write||(manual&&data.write_urls.includes(address)))
  const canSave=$derived(validUrl&&dirty&&(target||manual)&&!!form.name.trim()&&(active||!(hasInput||stored||form.custom_ca||form.mode==='write')))
  const portable=$derived({
    name:form.name,url:address,kind:form.kind,auth:form.auth,mode:form.mode,
    timeout:form.timeout,retries:form.retries,credential:'',custom_ca:false
  })
  const stale=$derived(!!snapshot&&snapshot!==JSON.stringify(portable))
  function confirmDrop(){
    return !hasInput||confirm($t('Discard the account details you just entered?'))
  }
  function resetYaml(){yaml=original=snapshot='';yamlOpen=false}
  function discardYaml(){
    if(!pending||confirm($t('Discard your YAML edits?'))){yaml=original;error=notice=''}
  }
  function renderYaml(){
    void run(async()=>{
      if(pending&&!confirm($t('Discard your YAML edits?')))return
      const result=await api<{yaml:string}>('connections/yaml',{config:portable})
      yaml=original=result.yaml
      snapshot=JSON.stringify(portable)
    })
  }
  function importYaml(source?:File){
    if(file)file.value=''
    if(!source)return
    void run(async()=>{
      if(source.size>16384||!source.size)throw new Error('Use a YAML file up to 16 KiB.')
      if(pending&&!confirm($t('Discard your YAML edits?')))return
      yaml=await source.text()
      if(stale){original='';snapshot=''}
    })
  }
  function downloadYaml(){
    if(pending||stale||!original)return
    const a=document.createElement('a')
    a.download='jira-connection.yaml'
    a.href=URL.createObjectURL(new Blob([original],{type:'application/yaml'}))
    a.click()
    setTimeout(()=>URL.revokeObjectURL(a.href),1000)
  }
  function applyYaml(){
    void run(async()=>{
      const {config:next}=await api<{config:Config}>('connections/yaml',{yaml})
      const changed=next.url!==address||next.auth!==form.auth
      const option=changed?data.targets.find(t=>t.url===next.url&&t.auth==='none'&&next.auth==='none'&&t.credential==='fixture'):target
      if(next.mode==='write'&&!(changed?data.write_urls.includes(next.url):writable))
        throw new Error('Write access is disabled for this destination. Choose read or dry in YAML.')
      if(changed&&(stored||hasInput||(target&&target.credential!=='fixture'))){
        if(!confirm($t('The URL or authentication method will change. Clear the account and certificate in the form?')))return
      }else if(dirty&&!snapshot&&!confirm($t('Discard unsaved form changes and use the YAML settings?')))return
      if(changed){
        clearCredentials()
        form.credential=option?.credential??vault
        form.custom_ca=false
        replace=true
      }
      Object.assign(form,{name:next.name,url:next.url,kind:next.kind,auth:next.auth,mode:next.mode,timeout:next.timeout,retries:next.retries})
      issue=fields=preview=confirmation=''
      resetYaml()
      notice='Review the form and save the connection separately.'
    })
  }
  function empty():Config{return {name:'',url:'',kind:'dc',auth:'none',credential:vault,mode:'read',timeout:10,retries:1,custom_ca:false}}
  function useTarget(v:Target){
    clearCredentials();form.url=v.url;form.credential=v.credential;form.auth=v.auth;form.custom_ca=v.ca;form.mode='read'
  }
  function matchTarget(url:string,auth:string){
    clearCredentials();form.url=url;form.auth=auth
    const option=data.targets.find(t=>t.url===url.trim().replace(/\/+$/,'')&&t.auth===auth&&t.credential==='fixture')
    form.credential=option?.credential??vault
    replace=stored
    form.custom_ca=!!option?.ca
    if(form.mode==='write')form.mode='read'
  }
  function select(entry?:Connection,force=false){
    if(!force&&unsaved&&!confirm($t('Discard connection changes?')))return
    resetYaml();clearCredentials();id=entry?.id??'';form=entry?{...entry.config}:empty()
    if(!entry&&data.targets.length)useTarget(data.targets[0])
    if(entry&&!form.credential){form.credential=vault}
    baseline=JSON.stringify(form)
    issue=fields=preview=confirmation=error=notice=''
  }
  async function run(task:()=>Promise<void>){
    if(busy)return
    busy=true;error=notice=''
    try{await task()}catch(e){error=(e as Error).message}finally{busy=false}
  }
  async function reload(key?:string){
    data=await api<Registry>('connections')
    select(key?data.items.find(i=>i.id===key):data.items[0],true)
  }
  function save(){
    if(pending||!canSave)return
    void run(async()=>{
      if(manual&&!active&&(hasInput||stored))return
      const clear=stored&&!manual
      if(clear&&!confirm($t('Remove the encrypted account from this connection?')))return
      const config={...form,credential:active?form.credential:''}
      const credentials=manual&&active&&!keeping?{username,secret,ca:form.custom_ca?ca:''}:undefined
      const saved=await api<{id:string}>('connections',{id,rev:current?.rev??0,config,credentials,clear})
      clearCredentials()
      await reload(saved.id);notice=active?'Connection saved.':'Draft saved.'
    })
  }
  function check(project=''){
    if(!current||dirty||pending||!active)return
    void run(async()=>{
      await api('connections/'+id+'/check',{rev:current?.rev,project})
      await reload(id)
    })
  }
  function remove(){
    if(!confirm($t('Remove this connection? Jira projects will remain unchanged.')))return
    void run(async()=>{await api('connections/'+id+'/remove',{rev:current?.rev});await reload()})
  }
  function edit(apply=false){
    void run(async()=>{
      if(!issue.startsWith(report?.project+'-'))throw new Error('Select the matching project.')
      const result=await api<{applied:boolean,payload:unknown}>('connections/'+id+'/edit',{rev:current?.rev,issue,fields:JSON.parse(fields),confirm:apply?confirmation:''})
      preview=result.applied?'':JSON.stringify(result.payload,null,2);confirmation=''
      if(result.applied)notice='Change applied.'
    })
  }
  onMount(()=>{void run(()=>reload())})
</script>
<svelte:window onbeforeunload={e=>{if(unsaved){e.preventDefault();e.returnValue=true}}}/>
<div class="connections" data-unsaved={unsaved}>
  <section class="directory" aria-label={$t("Connections")}>
    <h2><Cable/> Jira</h2>
    <button class="link add" disabled={busy} onclick={()=>select()}><Plus size={16}/>{$t('New connection')}</button>
    <div class="entries">
    {#each data.items as item}
      <button aria-pressed={item.id===id} class={["entry",{active:item.id===id}]} disabled={busy} onclick={()=>select(item)}>
        <span class={["dot",{ok:item.report?.ok,fail:item.report?.ok===false}]}></span>
        <span><strong>{item.config.name}</strong><small>{$t(modes[item.config.mode])} · {$t(!item.config.credential?'Draft':!item.report?'Unchecked':item.report.ok?'Connected':'Failed')}</small></span>
      </button>
    {/each}
    </div>
    <small>{$t('Connections are separate from simulator routing.')}</small>
  </section>
  <div class="detail">
    <section>
      <div class="row heading">
        <h2>{current?.config.name??$t('New connection')}</h2>
        {#if dirty}<small>{$t('Unsaved edits')}</small>{/if}
      </div>
      <details bind:open={yamlOpen}>
        <summary>{$t('Connection YAML')}</summary>
        <fieldset disabled={busy}>
          <small>{$t('Only connection settings travel with YAML. Keep usernames, passwords, tokens and certificates out of this editor.')}</small>
          <div class="actions">
            <button type="button" class="link" disabled={!validUrl||!form.name.trim()} onclick={renderYaml}>{$t('Load from form')}</button>
            <input hidden type="file" accept=".yaml,.yml" bind:this={file} onchange={e=>importYaml(e.currentTarget.files?.[0])}/>
            <button type="button" class="link" onclick={()=>file?.click()}>{$t('Import YAML')}</button>
            <button type="button" class="link" disabled={!original||pending||stale} onclick={downloadYaml}>{$t('Download YAML')}</button>
          </div>
          {#if stale}<small>{$t('The form has changed. Load it again before editing YAML.')}</small>{/if}
          <label>{$t('Connection settings in YAML')}
            <textarea class="yaml" rows="9" maxlength="16384" autocomplete="off" disabled={stale} spellcheck="false" bind:value={yaml}></textarea>
          </label>
          {#if pending}
            <small>{$t('Apply or discard your YAML edits to unlock the form.')}</small>
            <div class="actions">
              <button type="button" disabled={!yaml.trim()} onclick={applyYaml}>{$t('Apply to form')}</button>
              <button type="button" class="link" onclick={discardYaml}>{$t('Discard YAML edits')}</button>
            </div>
          {/if}
          {#if error}<div role="alert">{$t(error)}</div>{/if}
        </fieldset>
      </details>
      {#if pending&&!yamlOpen}
        <button type="button" class="link" onclick={()=>yamlOpen=true}>{$t('Apply or discard your YAML edits to unlock the form.')}</button>
      {/if}
      <form onsubmit={e=>{e.preventDefault();yamlOpen=false;save()}}>
        <fieldset disabled={busy||pending} class="connection-fields">
          <div class="block">
          <h3><span class="step-number" aria-hidden="true">1</span>{$t('Identify the Jira site')}</h3>
          {#if target?.credential==='fixture'}
            <small>{$t('The simulator uses synthetic issues. Keep this address to try it, or enter your Jira HTTPS address before choosing an account.')}</small>
          {/if}
          <div class="pair">
            <label>{$t('Connection name')}<input required maxlength="100" placeholder="Service desk" bind:value={form.name}/></label>
            <label>{$t('Jira deployment')}<select bind:value={form.kind}><option value="server">Server</option><option value="dc">Data Center</option><option value="cloud">Cloud</option></select></label>
          </div>
          <label>{$t('Base URL')}
            <input type="url" required maxlength="1024" placeholder="https://jira.example.org" list="jira-targets" value={form.url} oninput={e=>{if(confirmDrop())matchTarget(e.currentTarget.value,form.auth);else e.currentTarget.value=form.url}}/>
          </label>
          {#if address&&!validUrl}
            <small role="alert">{$t('Enter a Jira base URL without a username, password, query or fragment.')}</small>
          {:else}
            <small>{$t('Review the URL before entering credentials. Use the site root including any Jira context path.')}</small>
          {/if}
          <datalist id="jira-targets">
            {#each [...new Set(data.targets.map(t=>t.url))] as url}<option value={url}></option>{/each}
          </datalist>
          </div>
          <div class="block">
          <h3><span class="step-number" aria-hidden="true">2</span>{$t('Sign-in details')}</h3>
          {#if target?.credential==='fixture'}
            <small>{$t('Leave the fixture account selected. The simulator needs no password.')}</small>
          {:else if form.auth==='none'}
            <small>{$t('Anonymous access sends no credentials. Choose Basic for a username and password or API token, or Bearer for a personal access token.')}</small>
          {:else if manual&&!keeping}
            <small>{$t('Use an account that can browse the project. Grant only the permissions you need.')}</small>
          {/if}
          <div class="pair">
            <label>{$t('Authentication')}<select value={form.auth} onchange={e=>{if(confirmDrop())matchTarget(form.url,e.currentTarget.value);else e.currentTarget.value=form.auth}}>
              {#each Object.entries(methods) as [key,title]}<option value={key}>{$t(title)}</option>{/each}
            </select></label>
            {#if matching.length||!manual}
              <label>{$t('Account source')}<select value={form.credential} onchange={e=>{
                if(!confirmDrop()){e.currentTarget.value=form.credential;return}
                if(e.currentTarget.value===vault){clearCredentials();form.credential=vault;form.custom_ca=false;form.mode='read';replace=true}
                else useTarget(matching.find(t=>t.credential===e.currentTarget.value)!)
              }}>
                {#if !target&&!manual}<option value={form.credential} disabled>{$t('Unavailable')}</option>{/if}
                <option value={vault}>{$t('Enter manually')}</option>
                {#each matching as option}<option value={option.credential}>{option.credential}</option>{/each}
              </select></label>
            {/if}
          </div>
          {#if !target&&!manual}
            <small role="alert">{$t('This account source is unavailable. Select another one or enter credentials manually.')}</small>
          {/if}
          {#if manual}
            {#if keeping}
              <div class="actions">
                <small><ShieldCheck size={15}/> {$t('Encrypted credentials saved')}</small>
                <button type="button" class="link" onclick={()=>{replace=true;form.custom_ca=false}}>{$t('Replace credentials')}</button>
              </div>
            {:else}
              <div class={["auth-fields",{pair:form.auth==='basic'}]}>
              {#if form.auth==='basic'}
                <label>{$t('Username or email')}<input autocomplete="off" maxlength="320" spellcheck="false" bind:value={username}/></label>
              {/if}
              {#if form.auth!=='none'}
                <label>{$t(form.auth==='basic'?'Password or API token':'Access token')}<input type="password" maxlength="8192" autocomplete="new-password" bind:value={secret}/></label>
              {/if}
              </div>
              <label class="trust"><input type="checkbox" checked={form.custom_ca} onchange={e=>{
                if(ca&&!confirm($t('Discard the public CA certificate?'))){e.currentTarget.checked=true;return}
                form.custom_ca=e.currentTarget.checked;ca=''
              }}/>{$t('Add a private CA certificate')}</label>
              {#if form.custom_ca}
                <label>{$t('Public CA certificate (PEM)')}<textarea maxlength="65536" spellcheck="false" bind:value={ca}></textarea></label>
                <small>{$t('Paste only public certificates. Never include a private key.')}</small>
              {/if}
              {#if stored&&current}
                <small>{$t('Re-enter the account and any custom CA for the new settings.')}</small>
                <button type="button" class="link" onclick={()=>{if(current&&confirmDrop()){clearCredentials();form.url=current.config.url;form.credential=vault;form.auth=current.config.auth;form.custom_ca=current.config.custom_ca;form.mode=current.config.mode}}}>{$t('Keep saved credentials')}</button>
              {/if}
              {#if !data.vault}
                <small role="alert">{$t('The server needs ARIADNE_JIRA_KEY to save credentials.')}</small>
              {:else if !secure}
                <small role={address?"alert":undefined}>{$t('Use an HTTPS Jira URL to save an account.')}</small>
              {:else if !complete&&stored}
                <small>{$t('Re-enter the account or restore the saved settings before saving.')}</small>
              {:else if !complete}
                <small>{$t('Complete the account details or leave all fields blank to save a draft.')}</small>
              {:else}
                <small>{$t('Account details are encrypted on the server and never shown again.')}</small>
              {/if}
            {/if}
          {/if}
          </div>
          <div class="block">
          <h3><span class="step-number" aria-hidden="true">3</span>{$t('Request settings')}</h3>
          <small>{$t('Start with read-only access. Keep the default timeout and retries unless requests regularly time out.')}</small>
          <div class="requests">
            <label>{$t('Access mode')}<select bind:value={form.mode}>
              {#each Object.entries(modes) as [key,title]}<option value={key} disabled={key==='write'&&!writable}>{$t(title)}</option>{/each}
            </select></label>
            <label>{$t('Timeout (seconds)')}<input type="number" required min="1" max="60" bind:value={form.timeout}/></label>
            <label>{$t('Read retries')}<input type="number" required min="0" max="3" bind:value={form.retries}/></label>
          </div>
          <small>{$t('Read-only checks permissions. Dry-run also previews changes.')} {#if !writable}{$t('Only the installation administrator can enable writes for this URL.')}{/if}</small>
          {#if form.mode==='write'}<small class="warning">{$t('This mode allows real Jira edits after you preview the change and confirm the issue key.')}</small>{/if}
          {#if target?.ca}<label class="trust"><input type="checkbox" bind:checked={form.custom_ca}/>{$t('Trust the configured CA bundle')}</label>{/if}
          </div>
          <div class="block">
          <h3><span class="step-number" aria-hidden="true">4</span>{$t('Save and verify access')}</h3>
          {#if !form.name.trim()||!validUrl}
            <small>{$t('Enter a name and a valid site address before saving.')}</small>
          {:else if !active}
            <small>{$t('Drafts cannot be tested or used for projects. Complete the account settings and save the connection first.')}</small>
          {:else}
            <small>{$t('Saving does not contact Jira. Test connection uses the saved account to list projects and check permissions at this address.')}</small>
            <strong class="destination">{address} · {$t(methods[form.auth])} · {$t(modes[form.mode])}</strong>
          {/if}
          <div class="actions save">
            <button type="submit" disabled={!canSave}>{$t(active?'Save connection':'Save draft')}</button>
            {#if dirty}
              <button type="button" class="link" onclick={()=>select(current)}>{$t('Reset form')}</button>
            {/if}
            {#if current}
              <button type="button" class={{link:dirty||!active}} disabled={dirty||!active} onclick={()=>check()}><RefreshCw size={15}/>{$t('Test connection')}</button>
              <button type="button" class="link trash" onclick={remove}><Trash2 size={15}/>{$t('Remove')}</button>
            {/if}
          </div>
          </div>
        </fieldset>
      </form>
      {#if busy||notice}<div role="status">{$t(busy?'Working…':notice)}</div>{/if}
      {#if error&&!yamlOpen}<div role="alert">{$t(error)}</div>{/if}
    </section>
    {#if report&&!pending}
      <section>
        <h2><ShieldCheck/>{$t('Last check')}</h2>
        <p>{current?.checked?new Date(current.checked).toLocaleString():''} · {$t(report.ok?'Connected':'Failed')}</p>
        {#if report.error}<div role="alert">{$t(report.error)}</div>{/if}
        {#if report.projects}
          <label>{$t('Jira project')}<select disabled={busy} value={report.project} onchange={e=>check(e.currentTarget.value)}>
            {#each report.projects as project}<option value={project.key}>{project.key} · {project.name}</option>{/each}
          </select></label>
          <small>{$t('Changing this selection checks another project. It does not create a project in Ariadne.')}</small>
          {#each Object.entries(report.permissions??{}) as [permission,allowed]}
            <div class="permission"><span>{$t(permissions[permission])}</span><strong class={{yes:allowed}}>{$t(allowed?'Allowed':'Denied')}</strong></div>
          {/each}
          {#if report.ok}
            <p class="next">{$t('The account can browse this project. Open New project and choose this connection to set up routing classes.')}</p>
          {:else if report.permissions?.BROWSE_PROJECTS===false}
            <p class="next warning">{$t('Ask your Jira administrator for permission to browse this project, then test again.')}</p>
          {/if}
          {#if form.mode!=='read'&&report.ok&&report.permissions?.EDIT_ISSUES}
            <fieldset disabled={busy}>
              <label>{$t('Issue key')}<input bind:value={issue} oninput={()=>preview=confirmation=''} placeholder={report.project+'-101'}/></label>
              <label>{$t('Jira fields (JSON)')}<textarea bind:value={fields} oninput={()=>preview=confirmation=''} placeholder={'{"components":[{"id":"10001"}]}'}></textarea></label>
              <button disabled={!issue||!fields} onclick={()=>edit()}>{$t('Preview change')}</button>
              {#if preview}
                <pre>{preview}</pre>
                {#if form.mode==='write'}
                  <label>{$t('Type the issue key to confirm a Jira write')}<input bind:value={confirmation}/></label>
                  <button disabled={confirmation!==issue} onclick={()=>edit(true)}>{$t('Apply to Jira')}</button>
                {/if}
              {/if}
            </fieldset>
          {/if}
        {/if}
      </section>
    {/if}
  </div>
</div>
<style>
  .connections{display:grid;grid-template-columns:minmax(210px,1fr) minmax(0,2.1fr);gap:20px;align-items:start;max-width:1220px}
  details{margin:0 0 18px;border-block:1px solid var(--line);padding:12px 0}
  summary{cursor:pointer;font-size:14px;font-weight:600}
  details fieldset{margin-top:12px}
  .yaml{font:13px/1.55 ui-monospace,monospace;min-height:14em;width:100%;resize:vertical}
  .detail,fieldset{display:grid;gap:16px;min-width:0}
  .directory{min-width:0}
  .entry{display:flex;width:100%;justify-content:flex-start;text-align:left;background:transparent;color:var(--ink);height:auto;padding:14px 10px;margin-bottom:6px;white-space:normal;overflow-wrap:anywhere}
  .entry.active{background:var(--selected);color:var(--accent-strong);box-shadow:inset 3px 0 var(--accent)}
  .entry:hover:enabled{background:var(--paper);color:var(--ink)}
  small{display:block;color:var(--muted);font-size:12px;font-weight:450;margin-top:4px}
  .dot{width:8px;height:8px;border-radius:50%;background:var(--control);flex:none}
  .dot.ok{background:var(--green)}.dot.fail{background:var(--danger)}
  .pair{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:16px}
  .actions,.permission{display:flex;align-items:center;gap:10px;flex-wrap:wrap}
  .trust input{width:16px}.actions{margin-top:8px}
  .permission{justify-content:space-between;border-bottom:1px solid var(--line);padding:14px 0;font-size:13px}
  .permission:last-child{border:0}.yes{color:var(--green)}
  .trash,[role=alert]{color:var(--danger)}.trash{margin-left:auto}
  [role]{margin-top:16px;font-size:14px}
  pre{white-space:pre-wrap;overflow-wrap:anywhere}



  .connections .detail>section,.directory{container-type:inline-size}
  .directory .add{margin-bottom:8px}
  .entries{max-height:48vh;overflow:auto;scrollbar-width:thin}
  .directory>small{padding-top:14px;border-top:1px solid var(--line);line-height:1.55}
  .entry span,.block label{min-width:0}
  .heading{align-items:baseline;margin-bottom:12px}
  .heading small{color:var(--warning)}
  .requests{display:grid;grid-template-columns:minmax(0,1.4fr) repeat(2,minmax(0,1fr));gap:14px;align-items:end}
  .block{min-width:0;display:grid;gap:14px}
  .block+.block{border-top:1px solid var(--line);padding-top:20px}
  .block h3{margin:0;font-size:16px;display:flex;align-items:center;gap:10px;letter-spacing:-.25px}
  .destination{font-size:13px;overflow-wrap:anywhere}
  .detail .next{margin:14px 0;line-height:1.55}
  .warning{color:var(--warning)}
  .detail{overflow-wrap:anywhere}
  .block small{line-height:1.5;margin:0}
  .block label+small,.requests+small{margin-top:-7px}
  .auth-fields:empty{display:none}
  .trust{display:grid;grid-template-columns:16px minmax(0,1fr);align-items:start;gap:8px;font-weight:500;cursor:pointer}
  .actions.save button:disabled:not(.link){background:var(--paper);color:var(--muted)}

  @container(max-width:560px){
    .requests,.pair{grid-template-columns:minmax(0,1fr)}
    .actions.save{align-items:stretch}
    .actions.save button[type=submit]{width:100%}
  }
  @media(max-width:1024px){
    .connections{grid-template-columns:minmax(0,1fr);gap:14px}
    .directory{display:grid;grid-template-columns:1fr auto;align-items:center;gap:6px}
    .directory h2,.directory .add{margin:0}
    .entries,.directory>small{grid-column:1/-1}
    .entries{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(185px,100%),1fr));max-height:190px}
  }

</style>
