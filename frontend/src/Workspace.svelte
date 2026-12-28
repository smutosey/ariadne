<script lang="ts">
  import { t } from './i18n'
  import Language from './Language.svelte'
  import { onMount, tick } from 'svelte'
  import { ArrowRight, Inbox, Tags, BookOpenCheck, BrainCircuit, ChevronRight, Download, FileCode2, LogOut,
    ChartNoAxesCombined, ClipboardList, Link2, Cable, Play, RefreshCw, Save, Search, Settings2, Users, Undo2, Upload, CalendarClock, History, GitFork, Eye, EyeOff, X, CornerDownLeft, Folder, FolderPlus, FlaskConical, Activity, Waypoints } from '@lucide/svelte'
  import { api, ApiError, fromDraft, toDraft, type Draft, type Tuning, type Session, type Project, type Decision } from './workspace'
  import Experiments from './Experiments.svelte'
  import Activation from './Activation.svelte'
  import LabelReview from './LabelReview.svelte'
  import Quality from './Quality.svelte'
  import Relevance from './Relevance.svelte'
  import Routing from './Routing.svelte'
  import Desk from './Desk.svelte'
  import Processing from './Processing.svelte'
  import Simulator from './Simulator.svelte'
  import ProjectSetup from './ProjectSetup.svelte'
  import ProfileEditor from './ProfileEditor.svelte'
  import IssueInbox from './IssueInbox.svelte'
  import Brand from './Brand.svelte'
  import Thread from './Thread.svelte'
  import Review from './Review.svelte'
  import Automation from './Automation.svelte'
  import Connections from './Connections.svelte'
  import Access from './Access.svelte'
  import Insights from './Insights.svelte'
  import Audit from './Audit.svelte'
  import './workspace.css'

  let fileInput = $state<HTMLInputElement>()
  let session = $state<Session>()
  let oidc = $state(false)
  let username = $state('')
  let password = $state('')
  let key = $state('')
  let project = $state<Project>()
  let draft = $state<Draft>()
  let yaml = $state('')
  // Preserve YAML comments and formatting while the form remains unchanged.
  let pairedYaml = ''
  let pairedDraft = ''
  function rememberPair(form: Draft, text: string) {
    pairedDraft = JSON.stringify(form)
    pairedYaml = text
  }
  let issue = $state('')
  let issueInput = $state<HTMLInputElement>()
  let result = $state<Decision>()
  let busy = $state('Opening workspace…')
  let error = $state('')
  let conflict = $state(false)
  let notice = $state('')
  let tab = $state('Check issue')
  let deskIssue=$state<string>()
  let reviewIssue=$state<string>()
  let includeQwen = $state(true)
  let includeLora = $state(true)
  let qwenLimit = $state(0)
  let retrieveExamples = $state(false)
  let neighbors = $state(5)
  const qwenReady = $derived(project?.qwen === 'ready')
  const loraReady = $derived(project?.lora === 'ready')
  const compareQwen = $derived(qwenReady && includeQwen)
  const unavailable = (name: string) =>
    (!qwenReady && name === project?.qwen_name) || (!loraReady && name === project?.lora_name)
  const admin = $derived(session?.role === 'admin')
  const role = $derived(session?.roles?.[key] ?? session?.role)
  const canCheck = $derived(admin || role === 'operator')
  const canTrain = $derived(admin || role === 'ml_engineer')
  const canConfigure = $derived(admin || role === 'project_admin')
  const pages = $derived([
    { name:'Check issue', icon:Search, show:canCheck, group:'Issue handling',
      title:'Issue preview', help:'See the predicted route, proposed fields and similar issues before making a decision.' },
    { name:'Duty desk', icon:Inbox, show:canCheck&&project?.simulator!==false, group:'Issue handling',
      title:'Duty desk', help:'Review incoming issues, choose a route and verify dispatch in the simulator.' },
    { name:'Processing', icon:Activity, show:canCheck&&project?.simulator!==false, group:'Issue handling',
      title:'Incoming queue', help:admin?'Track incoming issues, inspect failures and retry interrupted work.':'Track incoming issues and inspect processing results.' },
    { name:'Review', icon:ClipboardList, show:canCheck&&project?.simulator!==false, group:'Issue handling',
      title:'Routing corrections', help:'Suggest a different route and follow the outcome of each correction.' },
    { name:'Analytics', icon:ChartNoAxesCombined, show:true, group:'Issue handling',
      title:'Routing analytics', help:'Compare issue volume, confirmed accuracy and automation across periods.' },
    { name:'Data quality', icon:Tags, show:admin, group:'Project configuration',
      title:'Training labels', help:'Find conflicting labels and review examples before training.' },
    { name:'Models', icon:BrainCircuit, show:true, group:'Project configuration',
      title:'Model comparison', help:'Compare evaluation results and see which model is active.' },
    { name:'Automation', icon:CalendarClock, show:canTrain, group:'Project configuration',
      title:admin?'Scheduled jobs':'Search index', help:admin?'Schedule training and index updates, preview run times and inspect job history.':'Choose when the search index refreshes and check its latest update.' },
    { name:'Profile', icon:Settings2, show:canConfigure, group:'Project configuration',
      title:'Project settings', help:'Define routing fields, rules and the history filter used for training.' },
    { name:'YAML', icon:FileCode2, show:canConfigure, group:'Project configuration',
      title:'Profile YAML', help:'Edit the project configuration as text or transfer it between installations.' },
    { name:'Routing', icon:Waypoints, show:admin && project?.simulator !== false, group:'Project configuration',
      title:'Routing policy', help:'Set project actions and test conditions. The global write switch affects every simulator project.' },
    { name:'Audit', icon:History, show:admin, group:'Project configuration',
      title:'Project audit', help:'Filter events by date, category or text and export the selected history.' },
    { name:'Jira simulator', icon:FlaskConical, show:admin && project?.simulator !== false, group:'Project configuration',
      title:'Simulator issues', help:'Create synthetic issues and inspect the events they send to Ariadne.' },
    { name:'New project', icon:FolderPlus, show:admin, group:'Administration',
      title:'Project setup', help:'Choose a source project, map its fields and define routing classes.' },
    { name:'Connections', icon:Cable, show:admin, group:'Administration',
      title:'Jira connections', help:'Configure Jira addresses and credentials, then check project permissions.' },
    { name:'Access', icon:Users, show:admin, group:'Administration',
      title:'Users and API tokens', help:'Assign project roles to local users and manage API tokens for integrations.' },
  ].filter(item => item.show))
  const activePage = $derived(pages.find(item => item.name === tab))
  const globalPage = $derived(activePage?.group === 'Administration')
  const path = $derived('projects/' + encodeURIComponent(key))
  const dirty = $derived(Boolean(project && draft && (project.yaml !== yaml || JSON.stringify(draft) !== JSON.stringify(toDraft(project.profile)))))
  const percent = (n: number | null) => n == null ? $t('n/a') : (n * 100).toFixed(1)+'%'

  let switcher=$state<HTMLDialogElement>()
  let query=$state('')
  let selectedPage=$state(0)
  let reveal=$state(false)
  const shortcuts=$derived(pages.filter(p=>
    (key || p.group==='Administration') &&
    [p.name,$t(p.name),$t(p.title),$t(p.group),$t(p.help)].some(label=>label.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase()))
  ))
  function resetMatches(){
    selectedPage=0
    switcher?.querySelector('.matches')?.scrollTo(0,0)
  }
  async function findPage(){
    if(!session||!switcher||busy)return
    query=''
    await tick()
    switcher?.showModal()
    resetMatches()
    switcher?.querySelector('input')?.focus()
  }
  async function visit(name:string){
    switcher?.close()
    changeTab(name)
    await tick()
    document.querySelector('.tabs [aria-pressed=true]')?.scrollIntoView({block:'nearest',inline:'nearest'})
  }
  async function keyboard(e:KeyboardEvent){
    if(!session||e.isComposing||document.querySelector('dialog.desk-routing[open]'))return
    if((e.ctrlKey||e.metaKey)&&e.code==='KeyK'){
      e.preventDefault()
      if(switcher?.open)switcher.close()
      else void findPage()
      return
    }
    if(!switcher?.open||!shortcuts.length)return
    if(e.key==='Enter'&&e.target instanceof HTMLInputElement){
      e.preventDefault()
      void visit(shortcuts[selectedPage].name)
    }
    if(e.key==='ArrowDown'||e.key==='ArrowUp'){
      e.preventDefault()
      selectedPage=(selectedPage+(e.key==='ArrowDown'?1:-1)+shortcuts.length)%shortcuts.length
      await tick()
      switcher?.querySelector('[aria-selected=true]')?.scrollIntoView({block:'nearest'})
    }
  }

  function clearSession() {
    reveal=false
    session = undefined
    result = project = draft = undefined
    key = issue = yaml = password = pairedDraft = pairedYaml = ''
  }
  async function run(label: string, task: () => Promise<void>) {
    if (busy) return
    busy = label
    conflict = false
    error = notice = ''
    try {
      await task()
    } catch (e) {
      if (e instanceof ApiError && e.status === 401) {
        const active = !!session
        clearSession()
        if (active) error = 'Session expired. Please sign in again.'
        else if (label !== 'Opening workspace…') error = 'Sign-in failed. Check your username and password.'
      } else if (e instanceof ApiError && e.status === 409) {
        conflict = true
        error = 'Another session changed this project. Copy your edits before reloading the saved profile.'
      } else error = e instanceof Error ? e.message : 'Request failed.'
    } finally { busy = '' }
  }

  function apply(p: Project) {
    project = p
    draft = toDraft(p.profile)
    yaml = p.yaml
    rememberPair(draft, yaml)
    result = undefined
  }
  async function openProject(id: string) {
    if(globalPage) tab='Check issue'
    deskIssue=reviewIssue=undefined
    key = id
    includeQwen = true
    includeLora = true
    qwenLimit = 0
    retrieveExamples = false
    neighbors = 5
    if (!pages.some(item => item.name === tab)) tab = canCheck ? 'Check issue' : 'Models'
    project = draft = result = undefined
    issue = yaml = ''
    if (!id) { if (admin) tab='New project'; return }
    const p = await api<Project>(path)
    apply(p)
    if (!pages.some(item => item.name === tab)) tab = canCheck ? 'Check issue' : 'Models'
    if(role==='operator' && p.simulator!==false) tab='Duty desk'
    issue = p.sample || ''
  }
  async function start(login: boolean) {
    const credentials = login ? {user:username.trim(),password} : undefined
    password = '';reveal=false
    session = await api<Session>(login ? 'login' : 'session', credentials)
    tab = 'Check issue'
    await openProject(session.projects[0] || '')
  }
  function created(id:string) {
    void run('Loading project…',async()=>{
      session=await api<Session>('session')
      tab='Profile'
      await openProject(id)
    })
  }
  function discard() {
    if(document.querySelector('[data-desk-dirty=true]'))return confirm($t('Discard the selected route?'))
    if(document.querySelector('[data-settings-dirty=true]'))return confirm($t('Discard unsaved settings?'))
    if (document.querySelector('.connections[data-unsaved=true]'))
      return confirm($t('Discard connection changes?'))
    if (document.querySelector('.project-setup[data-unsaved=true]'))
      return confirm($t('Discard unsaved project setup?'))
    return !dirty || confirm($t('Discard unsaved profile changes?'))
  }
  function switchEditor(next: string) {
    if (!canConfigure || !project || !draft || busy) return
    const saved = project
    const form = draft
    const toYaml = next === 'YAML'
    void run('Checking profile draft…', async () => {
      const unchanged = toYaml ? JSON.stringify(form) === pairedDraft : yaml === pairedYaml
      if (!unchanged) {
        const input = toYaml ? {profile:fromDraft(form, $t)} : {yaml}
        const converted = await api<Pick<Project,'profile'|'yaml'>>('setup/yaml', input)
        if (converted.profile.project !== key ||
          (converted.profile.connection ?? null) !== (saved.profile.connection ?? null)) {
          throw new Error('The draft must use the current project and Jira connection.')
        }
        if (toYaml) yaml = converted.yaml
        else draft = toDraft(converted.profile)
        rememberPair(draft!, yaml)
      }
      tab = next
    })
  }
  function changeTab(next: string, selectedIssue?:string) {
    if (next === tab || busy || !pages.some(page => page.name === next)) return
    if ((tab === 'Profile' && next === 'YAML') || (tab === 'YAML' && next === 'Profile')) {
      switchEditor(next)
      return
    }
    if (!discard()) return
    if (dirty && project) apply(project)
    if(tab==='Data quality' || (tab==='Automation' && next==='Models'))void run('Loading project…',async()=>apply(await api<Project>(path)))
    deskIssue=next==='Duty desk' ? selectedIssue : undefined
    reviewIssue=next==='Review' ? selectedIssue : undefined
    tab = next
    conflict = false
    error = notice = ''
  }
  function changeProject(el: HTMLSelectElement) {
    if (!discard()) { el.value = key; return }
    run('Loading project…', () => openProject(el.value))
  }
  function update(action: 'train'|'activate'|'save'|'rollback', model?: string,tuning?:Tuning) {
    if (!project || !draft || !(action === 'save' ? canConfigure : canTrain)) return
    if (action === 'save' && (project.trained || project.candidate) &&
        !confirm($t('Saving this profile clears model selections and pending candidates. Return to rules only?'))) return
    if (action === 'activate' && (!model || unavailable(model))) return
    if (action === 'rollback' && (!project.previous || unavailable(project.previous) ||
        !confirm($t('Restore the previous model {model} for {project}?', {model:project.previous,project:key})))) return
    const current = project, form = draft
    const labels = { train:'Training on Jira history…', activate:'Activating model…', save:'Saving profile…', rollback:'Restoring previous model…' }
    run(labels[action], async () => {
      if (action === 'save') {
        const payload = tab === 'YAML' ? {yaml} : {profile:fromDraft(form, $t)}
        const saved = await api<Project>(path,{revision:current.revision,...payload},'PUT')
        apply(saved)
        notice = $t('Profile saved. Revision {n}.', {n:saved.revision})
      } else {
        const options = action === 'train' ? {
          tuning, include_qwen: !tuning && compareQwen,
          qwen_neighbors: !tuning && compareQwen && retrieveExamples ? neighbors : undefined,
          qwen_per_route: !tuning && compareQwen && !retrieveExamples && qwenLimit ? qwenLimit : undefined,
          include_lora: !tuning && compareQwen && loraReady && includeLora && !retrieveExamples && !qwenLimit,
        } : {model}
        apply(await api<Project>(path+'/'+action, {revision:current.revision, ...options}))
        notice = {train:'Training complete.',activate:'Model activated.',rollback:'Previous model restored.'}[action]
      }
    })
  }
  function saveActivation(activation:Project['activation']){
    if (!admin || !project || busy) return
    const revision=project.revision
    run('Saving activation mode…',async()=>{
      apply(await api<Project>(path+'/activation',{revision,activation},'PUT'))
      notice='Activation mode saved.'
    })
  }
  function check() {
    result = undefined
    run('Checking Jira issue…',async () => {
      result = await api<Decision>(path+'/check',{issue:issue.trim()})
    })
  }
  function download() {
    if (!project) return
    const a = document.createElement('a')
    a.href = URL.createObjectURL(new Blob([project.yaml],{type:'application/yaml'}))
    a.download = key+'-revision-'+project.revision+'.yaml'
    a.click()
    setTimeout(() => URL.revokeObjectURL(a.href),1000)
  }
  function importFile(el: HTMLInputElement) {
    const file = el.files?.[0]
    el.value = ''
    if (file && discard()) run('Reading YAML…',async () => {
      yaml = await file.text()
      notice = 'Draft loaded. Review it before saving.'
    })
  }
  async function keycloak() {
    const {url} = await api<{url:string}>('oidc/start', {})
    window.location.assign(url)
  }
  onMount(() => {
    void api<{enabled:boolean}>('oidc').then(config => oidc = config.enabled).catch(() => {})
    const denied = new URLSearchParams(location.search).get('oidc') === 'denied'
    if (denied) history.replaceState(null, '', '/workspace')
    busy = ''
    void run('Opening workspace…',() => start(false)).then(() => {
      if (denied && !session) error = 'Keycloak sign-in failed. Check your project access or try again.'
    })
  })
</script>

<svelte:head><title>{session&&activePage?$t(activePage.title):$t('Workspace')} · Ariadne</title></svelte:head>

<svelte:window onkeydown={keyboard} onbeforeunload={e => { if (dirty||document.querySelector('[data-unsaved=true],[data-settings-dirty=true],[data-desk-dirty=true]')) e.preventDefault() }}/>
<div class="workspace">
  {#if !session}
    <main class="login">
      <div class="poster">
        <div class="row"><Brand size={40}/><Language/></div>
        <div class="labyrinth"><Thread/></div>
        <div class="eyebrow">{$t("Jira routing workspace")}</div>
      </div>
      <div class="signin">
        <form onsubmit={e => {e.preventDefault(); run('Signing in…',() => start(true))}}>
          <h1>{$t("Sign in")}</h1>
          {#if oidc}
            <button type="button" class="oidc" disabled={!!busy} onclick={() => run('Signing in…',keycloak)}>
              {$t("Continue with Keycloak")}<ArrowRight size={16}/>
            </button>
            <div class="local-divider">{$t("or use a local account")}</div>
          {:else}
            <p>{$t("Use your local Ariadne account to open the workspace.")}</p>
          {/if}
          <fieldset disabled={!!busy}>
            <label>{$t("Username")}<input required autocomplete="username" bind:value={username}/></label>
            <div class="password-control">
              <label for="local-password">{$t("Password")}</label>
              <input id="local-password" type={reveal?'text':'password'} required autocomplete="current-password" bind:value={password}/>
              <button type="button" class="icon" aria-label={$t(reveal?'Hide characters':'Show characters')} onclick={()=>reveal=!reveal}>
                {#if reveal}<EyeOff size={17}/>{:else}<Eye size={17}/>{/if}
              </button>
            </div>
            {#if error}<div role="alert">{$t(error)}</div>{/if}
            <button type="submit">{$t(busy || 'Sign in')}<ArrowRight size={16}/></button>
          </fieldset>
        </form>
      </div>
    </main>
  {:else}
    <dialog class="switcher" bind:this={switcher} aria-label={$t('Find a section')}>
      <div class="switch-input">
        <Search size={19}/>
        <input role="combobox" aria-label={$t('Find a section')} aria-autocomplete="list" aria-expanded="true" aria-controls="sections"
          aria-activedescendant={shortcuts.length?'section-'+selectedPage:undefined} placeholder={$t('Find a section')} bind:value={query} oninput={resetMatches}/>
        <button class="icon" type="button" aria-label={$t('Close')} onclick={()=>switcher?.close()}><X size={18}/></button>
      </div>
      <div class="matches" id="sections" role="listbox" aria-label={$t('Workspace')}>
        {#each shortcuts as item,i}
          <button role="option" id={'section-'+i} aria-selected={selectedPage===i} tabindex="-1" type="button" onclick={()=>visit(item.name)}>
            <item.icon size={18}/><span><strong>{$t(item.title)}</strong><small>{$t(item.group)}</small></span>
            {#if selectedPage===i}<CornerDownLeft size={16}/>{/if}
          </button>
        {/each}
      </div>
      {#if !shortcuts.length}<p role="status">{$t('No matching sections')}</p>{/if}
    </dialog>
    <div class="shell">
      <aside>
        <Brand/>
        {#if session.projects.length}
          <label class="picker">
            <span class="eyebrow">{$t("Project")}</span>
            <Folder size={17}/>
            <select aria-label={$t('Project')} value={key} disabled={!!busy} onchange={e => changeProject(e.currentTarget)}>
              {#each session.projects as id}<option value={id}>{id}</option>{/each}
            </select>
          </label>
        {/if}
        {#if (project && draft) || admin}
          <button type="button" class="nav-trigger" aria-label={$t('Find a section')} aria-keyshortcuts="Control+k Meta+k" disabled={!!busy} onclick={findPage}>
            <Search size={16}/><span>{$t('Find a section')}</span><kbd>Ctrl K</kbd>
          </button>
          <nav class={['tabs',{admin}]} aria-label={$t('Workspace')}>
            {#each pages as page, index}
              {#if admin && page.group !== pages[index-1]?.group}
                <span class="nav-group">{$t(page.group)}</span>
              {/if}
              <button type="button" title={$t(page.help)} aria-pressed={tab===page.name} disabled={!!busy || (!key && page.group!=='Administration')} onclick={() => changeTab(page.name)}>
                <page.icon size={18}/>{$t(page.name)}
              </button>
            {/each}
            {#if project}<small class={{dirty}}>{dirty ? $t('Unsaved changes') : $t('Revision')+' ' + project.revision}</small>{/if}
          </nav>
        {/if}
        <div class="account">
          <div class="avatar" aria-hidden="true">{(session.display ?? session.user).slice(0,1).toUpperCase()}</div>
          <div class="identity">{session.display ?? session.user}<span>{$t(role?.replaceAll('_',' ') ?? '')}</span></div>
          <button type="button" aria-label={$t('Sign out')} title={$t('Sign out')} disabled={!!busy} onclick={() => {
            if (discard()) run('Signing out…',async () => { await api('logout',{}); clearSession() })
          }}><LogOut size={17}/></button>
        </div>
      </aside>
      <main class="desk">
        <div class="trail">
          <span class="trail-label">{$t("Workspace")}</span>
          {#if key && !globalPage}<ChevronRight size={14}/><strong>{key}</strong>{/if}
          <span class="read-only">
            {#if globalPage}{$t('Administration')}
            {:else if project?.connection_name}
              <Link2 size={15} aria-hidden="true"/>
              <span title={$t('Jira connection')}>{project.profile.connection?project.connection_name:$t('Built-in Jira simulator')}</span>
            {:else if project?.simulator === false}Jira
            {:else}{$t('Simulator data')}{/if}
          </span>
          <Language light/>
        </div>
        {#if activePage}
          <header class="page-intro">
            <h1>{$t(activePage.title)}</h1>
            <p>{$t(activePage.help)}</p>
          </header>
        {/if}
        {#if !session.projects.length && !globalPage}
          <section>{$t("No projects assigned. Contact your administrator.")}</section>
        {/if}
        {#if error}
          <div class="flash mismatch" role="alert">
            {$t(error)}
            {#if conflict}
              <button type="button" class="link" onclick={() => {
                if (discard()) run('Loading project…',() => openProject(key))
              }}>{$t("Reload saved profile")}</button>
            {/if}
          </div>
        {/if}
        {#if busy || notice}<div class="flash" role="status">{$t(busy || notice)}</div>{/if}
        {#if tab === 'Connections' && admin}
          <Connections/>
        {:else if admin && tab === 'Access'}
          <Access/>
        {:else if tab === 'New project' && admin}
          <ProjectSetup configured={session.projects} oncreated={created} oncancel={() => changeTab(key ? 'Check issue' : 'Connections')}/>
        {:else if !project || !draft}
          {#if !busy && key}<button onclick={() => run('Loading project…',() => openProject(key))}>{$t("Retry project")}</button>{/if}
        {:else if tab === 'Routing' && admin}
          {#key key}<Routing project={key}/>{/key}
        {:else if tab === 'Duty desk' && canCheck && project.simulator!==false}
          {#key key}<Desk {project} {path} {admin} initialIssue={deskIssue} onreview={id=>changeTab('Review',id)}/>{/key}
        {:else if tab === 'Processing' && canCheck}
          {#key key}<Processing project={key} {admin} openDesk={id=>changeTab('Duty desk',id)}/>{/key}
        {:else if tab === 'Jira simulator' && admin}
          {#key key}
            <Simulator project={key} oncheck={id=>{changeTab('Check issue');issue=id;check()}}/>
          {/key}
        {:else if tab === 'Check issue' && canCheck}
          <div class="panels triage">
            <section class="issue-form">
              <h2><Search/>{$t("Check a Jira issue")}</h2>
              <form onsubmit={e => {e.preventDefault();check()}}>
                <fieldset class="controls" disabled={!!busy}>
                  <label>{$t("Issue key")}<input required bind:this={issueInput} bind:value={issue} oninput={() => {result=undefined;error=''}} placeholder={key+'-1'}/></label>
                  <button type="submit" disabled={!issue.trim()}>{$t("Check issue")} <ArrowRight size={16}/></button>
                </fieldset>
              </form>
              <p class="safety-note">{$t("Test the saved profile without updating Jira.")}</p>
              {#if result?.ticket}
                <div class="ticket"><strong>{result.ticket.summary}</strong>
                  {#if result.ticket.description}<p>{result.ticket.description}</p>{/if}
                </div>
              {/if}
              <dl>
                <dt>{$t("Issue type")}</dt><dd>{project.profile.issue_type}</dd>
                <dt>{$t("Active model")}</dt><dd>{project.model || $t('Rules only')}</dd>
                <dt>{$t("Revision")}</dt><dd>{project.revision}</dd>
              </dl>
            </section>
            <section class="prediction" aria-live="polite">
              <div class="row"><h2><BookOpenCheck/>{$t("Routing preview")}</h2>
                {#if result}<span class="key">{issue.trim()}</span>{/if}
              </div>
              {#if result}
                <div class={['decision',{review:result.decision==='review'}]}>
                  <h3>{result.decision==='review' ? $t('Human review') : result.route}</h3>
                  <p class="reason">{$t(result.reason.replaceAll('_',' '))}</p>
                </div>
                <dl>{#each Object.entries(result.outputs) as [field,v]}<dt>{field}</dt><dd>{Array.isArray(v)?v.join(', '):v}</dd>{/each}</dl>
                <h4><Search size={15}/>{$t("Similar issues")}</h4>
                <ul>
                  {#each result.similar as match}
                    <li><span class="key">{match.id}</span><span>{match.summary}</span><b>{percent(match.score)}</b></li>
                  {:else}
                    <li class="none">{$t("No similar issues to display.")}</li>
                  {/each}
                </ul>
                {#if project.simulator!==false}<button type="button" class="link" disabled={!!busy} onclick={()=>changeTab('Review')}>
                  <ClipboardList size={16}/>{$t('Suggest a correction')}<ArrowRight size={15}/>
                </button>{/if}
                {#if result.comment_preview}<details class="comment"><summary>{$t('Comment preview')}</summary><p>{result.comment_preview}</p></details>{/if}
              {:else}
                <div class="route-guide">
                  <p>{busy?$t('Checking issue…'):$t('Check an issue to see the suggested route and similar tickets.')}</p>
                  <details>
                    <summary><GitFork size={16}/>{$t('Configured routes')}<strong>{Object.keys(project.profile.routes).length}</strong><ChevronRight size={16}/></summary>
                    <div class="route-list">
                      {#each Object.entries(project.profile.routes) as [name,fields]}
                        <div class="route-line"><b>{name}</b>
                          <div>{#each Object.entries(fields) as [field,v]}
                            <div><span>{field}</span> {Array.isArray(v)?v.join(', '):v}</div>
                          {/each}</div>
                        </div>
                      {/each}
                    </div>
                  </details>
                </div>
              {/if}
            </section>
          </div>
          {#key key}
            <IssueInbox {path} selected={result ? issue.trim() : undefined} revision={project.revision} disabled={!!busy}
              open={id => {
                issue = id
                issueInput?.scrollIntoView({block:'center'})
                check()
              }}
              expired={() => {clearSession();error='Session expired. Please sign in again.'}}
            />
          {/key}
        {:else if tab === 'Data quality' && admin}
          {#key key}<LabelReview {path} routes={project.profile.routes}/>{/key}
        {:else if tab === 'Models'}
          <section>
            <div class="row">
              <h2><BrainCircuit/>{$t("Project models")}</h2>
              {#if canTrain}
                <button disabled={!!busy} onclick={() => update('train')}><Play size={16}/>{$t("Train models")}</button>
              {/if}
            </div>
            <p>{$t("Training uses this project's available Jira history. Metrics are shown for validation data.")}</p>
            <div class="qwen">
              <div class="row">
                <span class={['badge',{review:!qwenReady}]}>
                  {qwenReady ? $t('Qwen ready') : project.qwen === 'offline' ? $t('Qwen offline') : $t('Qwen disabled')}
                </span>
                <button class="link" disabled={!!busy} onclick={() => run('Loading project…',async () => apply(await api<Project>(path)))}>
                  <RefreshCw size={14}/>{$t('Refresh status')}
                </button>
              </div>
              {#if qwenReady}
                {#if canTrain}
                  <label class="inline">
                    <input type="checkbox" role="switch" disabled={!!busy} bind:checked={includeQwen}/>
                    {$t('Include Qwen in comparison')}
                  </label>
                {/if}
                {#if canTrain && compareQwen}
                  <label class="inline">
                    <input type="checkbox" role="switch" disabled={!!busy} bind:checked={retrieveExamples}/>
                    {$t('Retrieve similar examples for Qwen')}
                  </label>
                  {#if retrieveExamples}
                    <label>{$t('Similar examples per request')}
                      <select bind:value={neighbors} disabled={!!busy}>
                        {#each [1,2,3,4,5,6,7,8] as n}<option value={n}>{n}</option>{/each}
                      </select>
                    </label>
                    <p>{$t('Ariadne selects examples from the training split for each request. Retrieval skips LoRA and requires manual activation.')}</p>
                  {:else}
                    <label>{$t('Qwen example limit per route')}
                      <select bind:value={qwenLimit} disabled={!!busy}>
                        <option value={0}>{$t('Installation default')}</option>
                        {#each [1,2,3,4,5,6,7,8] as n}<option value={n}>{n}</option>{/each}
                      </select>
                    </label>
                    {#if qwenLimit}
                      <p>{$t('Uses the earliest distinct training summaries per route. Capped runs skip LoRA and require manual activation.')}</p>
                    {/if}
                  {/if}
                {/if}
                <p>{$t('Training evaluates Qwen without changing its weights.')}
                  {#if project.models.length && !project.models.some(m => m.name === project?.qwen_name)}
                    {$t('This bundle excludes Qwen. Train a new bundle with Qwen selected to compare it.')}
                  {/if}
                </p>
              {:else}
                <p>{$t('TF-IDF is available. Qwen must be ready before you can activate it or roll back to it.')}</p>
              {/if}
              {#if project.lora}
                <div class="adapter">
                  <span class={['badge',{review:!loraReady}]}>
                    {loraReady ? $t('LoRA ready') : project.lora === 'offline' ? $t('LoRA offline') : $t('LoRA disabled')}
                  </span>
                  {#if canTrain && compareQwen && loraReady && !retrieveExamples && !qwenLimit}
                    <label class="inline">
                      <input type="checkbox" disabled={!!busy} bind:checked={includeLora}/>
                      {$t('Include Qwen LoRA in comparison')}
                    </label>
                  {/if}
                  <p>{$t('The comparison evaluates an adapter already fine-tuned locally. Use the CLI to fine-tune it.')}
                    {#if canTrain && loraReady && !compareQwen}
                      {$t('Include Qwen to compare it with LoRA.')}
                    {/if}
                  </p>
                </div>
              {/if}
            </div>
            <div class="model-state">
              <div>{$t("Active model")} <strong>{project.model || $t('Rules only')}</strong></div>
              {#if project.previous}
                <div class="previous">{$t("Previous model")} <strong>{project.previous}</strong>
                  {#if canTrain}
                    <button class="link" disabled={!!busy || unavailable(project.previous)} onclick={() => update('rollback')}><Undo2 size={15}/>{$t("Roll back")}</button>
                  {/if}
                </div>
              {/if}
            </div>
            {#key key+'-'+project.revision}
              <Activation {project} {admin} busy={!!busy} save={saveActivation}/>
            {/key}
            {#if project.candidate}
              <p class="flash review">{$t("The latest training run is awaiting approval. Routing stays unchanged until a candidate is activated.")}</p>
            {/if}
            {#if project.models.length}
              <div class="scroll">
                <table>
                  <thead><tr><th>{$t("Model")}</th><th>Macro F1</th><th>{$t("Accuracy")}</th><th>Recall @ 3</th><th>{$t("Status")}</th></tr></thead>
                  <tbody>
                    {#each project.models as m}
                      <tr class={{ chosen: !project.candidate && project.model === m.name }}>
                        <th scope="row">{m.name}</th>
                        {#each [m.macro_f1,m.accuracy,m.recall_at_3] as metric}
                          <td>
                            {#if metric != null}<span class="meter"><span style:width={percent(metric)}></span></span>{/if}
                            {percent(metric)}
                          </td>
                        {/each}
                        <td>
                          {#if !project.candidate && project.model===m.name}<span class={['badge',{review:unavailable(m.name)}]}>{$t(unavailable(m.name)?'Unavailable':'Active')}</span>
                          {:else if canTrain}<button class="link" disabled={!!busy || unavailable(m.name)} onclick={() => update('activate',m.name)}>{$t("Activate")} <ChevronRight size={15}/></button>
                          {:else if unavailable(m.name)}{$t('Unavailable')}
                          {:else}{$t("Available")}{/if}
                        </td>
                      </tr>
                    {/each}
                  </tbody>
                </table>
              </div>
            {:else}
              <div class="empty">{$t("No trained models for this profile yet.")}</div>
            {/if}
          </section>
          {#key key+'-'+project.revision}
            <Experiments sources={admin?session.projects:[]} {path} {project} {canTrain} busy={!!busy} train={tuning=>update('train',undefined,tuning)}/>
            {#if project.models.length}<Quality {project}/>{/if}
          {/key}
          {#if canTrain}{#key key}<Relevance project={key}/>{/key}{/if}
        {:else if tab === 'Analytics'}
          {#key key}<Insights {path}/>{/key}
        {:else if canCheck && tab === 'Review'}
          {#key key}<Review {path} {project} {admin} initialIssue={reviewIssue ?? (result ? issue.trim() : undefined)}/>{/key}
        {:else if canTrain && tab === 'Automation'}
          {#key key}<Automation project={key} {admin}/>{/key}
        {:else if admin && tab === 'Audit'}
          {#key key}<Audit project={key}/>{/key}
        {:else if canConfigure && (tab === 'Profile' || tab === 'YAML')}
          <form onsubmit={e => { e.preventDefault();update('save') }}>
            <div class="savebar">
              <span>{dirty ? $t('Unsaved changes') : $t('Saved profile · Revision')+' ' + project.revision}</span>
              <div class="line">
                <button type="button" class="link" disabled={!!busy || !dirty} onclick={() => {if (project && discard()){apply(project);error=notice=''}}}><RefreshCw size={14}/>{$t("Reset")}</button>
                <button type="submit" disabled={!!busy || !dirty}><Save size={16}/>{$t("Save profile")}</button>
              </div>
            </div>
            <p class="editor-hint">{$t('Switch between Profile and YAML to review the same draft. Only Save profile updates the project.')}</p>
            {#if project.trained || project.candidate}<p class="flash review">{$t("Saving a profile clears model selections and pending candidates. Train again after saving.")}</p>{/if}
            <fieldset disabled={!!busy}>
              {#if tab === 'Profile'}
                <ProfileEditor {admin} bind:draft/>
              {:else}
                <section>
                  <div class="row">
                    <input hidden type="file" accept=".yaml,.yml" bind:this={fileInput} onchange={e => importFile(e.currentTarget)}/>
                    <button type="button" class="link" onclick={() => fileInput?.click()}><Upload size={15}/>{$t("Import YAML")}</button>
                    <button type="button" class="link" onclick={download}><Download size={15}/>{$t("Export saved YAML")}</button>
                  </div>
                  <label>{$t("Profile draft")}<textarea class="yaml" spellcheck="false" rows="20" bind:value={yaml}></textarea></label>
                  <p>{$t("Saving validates this draft. If validation fails, the saved profile stays unchanged.")}</p>
                </section>
              {/if}
            </fieldset>
          </form>
        {/if}
      </main>
    </div>
  {/if}
</div>

<style>
  .editor-hint { font-size:13px; margin-bottom:16px; color:var(--muted) }
  .trail .read-only { white-space:normal; min-width:0; overflow-wrap:anywhere; max-width:100% }
  .qwen { border:1px solid var(--line); padding:12px 16px; border-radius:10px }
  .qwen > label:not(.inline) { display:block; margin-top:14px; max-width:32rem }
  @media(min-width:780px) {
    .qwen > label:not(.inline) { display:flex; align-items:center; gap:16px; max-width:none }
    .qwen select { width:auto; min-width:12rem; margin-top:0 }
  }
  .qwen .inline { margin-top:12px; width:fit-content; cursor:pointer }
  .adapter { margin-top:14px; padding-top:14px; border-top:1px solid var(--line) }
  .adapter input { flex:none }
  .workspace .qwen p { margin:8px 0 0 }
  .workspace .qwen input[role=switch] {
    appearance:none; width:34px; height:20px; padding:2px; border:none; flex:none;
    background:var(--muted); border-radius:16px; cursor:pointer
  }
  .qwen input[role=switch]:before { content:""; display:block; width:16px; height:16px; border-radius:50%; background:var(--surface) }
  .workspace .qwen input[role=switch]:checked { background:var(--green) }
  .qwen input[role=switch]:checked:before { transform:translateX(14px) }
  @media(forced-colors:active) {
    .workspace .qwen input[role=switch] { appearance:auto }
    .qwen input[role=switch]:before { display:none }
  }
</style>
