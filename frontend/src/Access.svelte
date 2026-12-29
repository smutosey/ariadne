<script lang="ts">
  import { t, language } from './i18n'
  import {onMount} from 'svelte'
  import {api,type Session} from './workspace'
  type User={user:string,enabled:boolean,managed:boolean,roles:Record<string,string>}
  const operations:Record<string,string>={view:'Read project settings',configure:'Change project settings',train:'Train models',models:'Activate or roll back models',manage:'Manage the search index',check:'Check a Jira issue',inbox:'Read incoming issues',results:'Read saved decisions',classify:'Classify text',search:'Find similar issues',stats:'Read processing statistics'}
  type Directory={users:User[],tokens:{name:string,id:string,projects:string[],scopes:string[],expires_at:string}[],scopes:string[]}
  let directory=$state<Directory>(), projects=$state<string[]>([]), name=$state(''), password=$state(''), enabled=$state(true), roles=$state<Record<string,string>>({})
  let label=$state(''), days=$state(30), grants=$state<string[]>([]), scopes=$state<string[]>([]), issued=$state('')
  let busy=$state(false), message=$state(''), editing=$state(false)
  let accountEdited=$state(false), tokenEdited=$state(false), issuing=$state(false)
  const unsaved=$derived(issuing||!!issued||accountEdited||tokenEdited)
  const accountProblem=$derived(
    !editing && directory?.users.some(u=>u.user===name) ? 'This account already exists. Use Edit to change it.' :
    name && (!/^[a-z0-9._-]{1,64}$/.test(name)||['admin','operator','viewer'].includes(name)) ? 'Choose a non-reserved name with up to 64 lowercase letters, digits, dots, hyphens or underscores.' :
    password && ([...password].length<16 || new TextEncoder().encode(password).length>1024) ? 'Use at least 16 characters and at most 1024 bytes' :
    enabled&&!Object.values(roles).some(Boolean) ? 'Assign a role in at least one project for an enabled account.' : '')
  const tokenProblem=$derived(
    label && (!label.trim()||new TextEncoder().encode(label).length>128) ? 'Use a nonblank token name of up to 128 bytes.' :
    !grants.length||!scopes.length ? 'Select at least one project and one operation.' : '')
  function edit(u?:User, saved=false){
    if(!saved&&accountEdited&&!confirm($t('Discard unsaved settings?')))return
    accountEdited=false
    name=u?.user??'';enabled=u?.enabled??true;roles={...u?.roles};password='';editing=!!u
  }
  async function act(op='',id=''){
    if(busy||(op==='user'&&accountProblem)||(op==='issue'&&tokenProblem))return
    busy=true;message=''
    try{
      if(op==='user'){
        await api('access/users',{create_only:!editing,user:name,password:password||undefined,enabled,roles:Object.fromEntries(Object.entries(roles).filter(([,v])=>v))})
        edit(undefined,true);message='Account saved.'
      }else if(op==='issue'){
        issuing=true
        issued=(await api<{token:string}>('access/tokens',{name:label,days,projects:grants,scopes})).token
        label='';scopes=[];grants=[];days=30;tokenEdited=false
      }else if(op==='revoke'){
        await api('access/tokens/'+id+'/revoke',{})
        issued='';message='Token revoked.'
      }else projects=(await api<Session>('session')).projects
      directory=await api<Directory>('access')
    }catch(e){message=(e as Error).message}finally{busy=false;issuing=false}
  }
  onMount(()=>{void act()})
</script>
<section class="accounts" data-settings-dirty={unsaved}>
  <h2>{$t("Local accounts")}</h2>
  <p class="step-hint">{$t("Give people a local account. For a service integration, skip to API tokens below.")}</p>
  {#if message}<p role="status">{$t(message)}</p>{/if}
  {#if directory}
    {#each directory.users as u}
      <div class={["record",{selected:editing&&name===u.user}]}>
        <strong>{u.user}</strong>
        <span>{u.enabled?Object.entries(u.roles).map(([k,v])=>k+' / '+$t(v.replaceAll('_',' '))).join(' · '):$t('Disabled')}</span>
        {#if u.managed}<button class="link" disabled={busy} onclick={()=>edit(u)}>{$t("Edit")}</button>{:else}<small>{$t("Environment")}</small>{/if}
      </div>
    {/each}
    <form oninput={()=>accountEdited=true} onsubmit={e=>{e.preventDefault();void act('user')}}>
      <fieldset disabled={busy}>
      <h3><span class="step-number" aria-hidden="true">1</span> {editing?$t('Edit account'):$t('New account')}</h3>
      <div class="fields">
        <label>{$t("Account name")}<input required maxlength="64" readonly={editing} autocomplete="off" bind:value={name}/></label>
        <label>{editing?$t('New password (optional)'):$t('Password')}<input type="password" minlength="16" required={!editing} placeholder={$t('16 characters minimum')} autocomplete="new-password" bind:value={password}/></label>
      </div>
      {#if editing}<p>{$t('Saving ends all active sessions for this account. Leave the password blank to keep it.')}</p>{/if}
      <fieldset>
      <legend><span class="step-number" aria-hidden="true">2</span> {$t('Project roles')}</legend>
      <div class="fields">
        {#each projects as key}
          <label>{$t("{key} role",{key})}<select bind:value={roles[key]}>
            <option value="">{$t("No access")}</option><option value="viewer">{$t("Viewer")}</option>
            <option value="operator">{$t("Operator")}</option><option value="ml_engineer">{$t("ML engineer")}</option><option value="project_admin">{$t("Project admin")}</option>
          </select></label>
        {/each}
      </div>
      </fieldset>
      {#if accountProblem}<small role="status">{$t(accountProblem)}</small>{/if}
      <div class="line"><label><input type="checkbox" bind:checked={enabled}/> {$t("Enabled")}</label>
        <button disabled={busy||!!accountProblem}>{editing?$t('Save account'):$t('Create account')}</button>
        {#if editing}<button type="button" class="link" onclick={()=>edit()}>{$t("Cancel")}</button>{/if}
      </div>
      </fieldset>
    </form>
  {/if}
</section>
{#if directory}
<section class="tokens">
  <h2>{$t("API tokens")}</h2>
  {#each directory.tokens as token}
    <div class="record"><strong>{token.name}</strong><span>{token.projects.join(', ')} · {token.scopes.join(', ')} · {$t('Expires')} {new Date(token.expires_at).toLocaleString($language)}</span>
      <button class="link revoke" disabled={busy||!!issued} onclick={()=>{if(confirm($t('Revoke this token immediately?')))void act('revoke',token.id)}}>{$t("Revoke")}</button></div>
  {:else}<p>{$t("No active tokens.")}</p>{/each}
  {#if issued}
    <div class="issued" role="status">
    <label>{$t("Copy this token now. It cannot be displayed again.")}<input readonly value={issued} onclick={e=>e.currentTarget.select()}/></label>
    <button onclick={()=>issued=''}>{$t("Dismiss")}</button>
    </div>
  {:else}
    <form oninput={()=>tokenEdited=true} onsubmit={e=>{e.preventDefault();void act('issue')}}>
      <h3><span class="step-number" aria-hidden="true">1</span> {$t("Name the integration and set an expiry")}</h3>
      <div class="fields">
        <label>{$t("Token name")}<input required disabled={busy} bind:value={label}/></label><label>{$t("Lifetime in days")}<input type="number" min="1" max="365" required disabled={busy} bind:value={days}/></label>
      </div>
      <fieldset class="scope" disabled={busy}><legend><span class="step-number" aria-hidden="true">2</span> {$t("Projects")}</legend><div class="line">{#each projects as k}<label><input type="checkbox" value={k} bind:group={grants}/> {k}</label>{/each}</div>
      </fieldset>
      <fieldset class="scope" disabled={busy}><legend><span class="step-number" aria-hidden="true">3</span> {$t("Allowed operations")}</legend><div class="line operations">{#each directory.scopes as s}<label><input type="checkbox" aria-label={s} value={s} bind:group={scopes}/> {s} · {$t(operations[s]??s)}</label>{/each}</div>
      </fieldset>
      {#if tokenProblem}<p role="status">{$t(tokenProblem)}</p>{/if}
      <button disabled={busy||!!tokenProblem}>{$t("Issue token")}</button>
    </form>
  {/if}
</section>
{/if}
<style>
  section+section{margin-top:22px}
  form{margin-top:24px}
  .fields{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(200px,100%),1fr));gap:16px;margin:12px 0}
  .line{flex-wrap:wrap;margin:15px 0}
  .record{display:flex;align-items:center;gap:14px;flex-wrap:wrap;border-bottom:1px solid var(--line);padding:12px 0;font-size:14px}
  input[type=checkbox]{width:auto;margin:0;accent-color:var(--accent)}

  section{container-type:inline-size}
  form{padding-top:20px;border-top:1px solid var(--line)}
  form h3{margin:0;font-size:16px}
  .accounts fieldset{gap:8px;min-width:0}
  legend{font-weight:620;font-size:14px;padding:0}
  .record{display:grid;grid-template-columns:minmax(0,1fr) minmax(0,2fr) auto;overflow-wrap:anywhere;line-height:1.55}
  .record strong,.record span{min-width:0}
  .record span{font-size:13px;color:var(--muted)}
  .record small{color:var(--muted)}
  .record.selected strong{color:var(--accent)}
  .record .revoke{color:var(--danger)}
  .scope{padding-top:4px}
  .scope .line{margin:4px 0 16px;gap:4px 18px}
  .scope .operations{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(280px,100%),1fr))}
  .scope label{cursor:pointer;min-height:36px;font-weight:500;overflow-wrap:anywhere}
  .scope input{flex:none}
  .accounts form .line{align-items:center;margin-bottom:0}
  .accounts form .line label{margin-inline-end:auto;cursor:pointer}
  .issued{display:grid;gap:14px}
  .issued button{justify-self:start}
  [role=status]{color:var(--muted);font-size:13px;line-height:1.55}
  @container(max-width:550px){
    .record{grid-template-columns:1fr auto;gap:2px 12px}
    .record span{grid-row:2;grid-column:1}
    .record :is(button,small){grid-column:2;grid-row:1/3}
    .accounts form .line label{width:100%;margin-bottom:6px}
  }

</style>
