// Fresh, disposable CPU Compose only. Exercises manual LAB dispatch via an operator session.
import {chromium, request} from 'playwright-core'
import {randomBytes} from 'node:crypto'
import {setTimeout as delay} from 'node:timers/promises'
import assert from 'node:assert/strict'

const port=Number(process.env.ARIADNE_TEST_PORT)
const secret=process.env.ARIADNE_ADMIN_PASSWORD
delete process.env.ARIADNE_ADMIN_PASSWORD
const disposable=/^ariadne-check-[0-9a-f]{16}$/.test(process.env.ARIADNE_TEST_PROJECT??'')
assert(secret && Number.isInteger(port) && port>0 && port<=65535 && ![8787,8788].includes(port)
  && (disposable || port>10000),'Use a disposable Compose project and its assigned test port')
const base='http://127.0.0.1:'+port
const path='projects/LAB/'
const desk=path+'desk'
const simulator=path+'simulator'
const outputs={customfield_101:'access',customfield_102:'tunnel'}
const fields=Object.keys(outputs)
const headers={'X-Ariadne':'1'}
const browser=await chromium.launch({channel:process.env.BROWSER_CHANNEL||'chrome',headless:true})
let stage='administrator login'

async function api(context,endpoint,method='GET',data,status=200){
  const res=await context.fetch(base+'/api/'+endpoint,{method,data,headers,maxRedirects:0})
  assert.equal(res.status(),status,endpoint+' returned HTTP '+res.status())
  return res.json()
}
async function waitForDecision(admin,key){
  const deadline=Date.now()+45000
  while(Date.now()<deadline){
    const row=(await api(admin,path+'processing')).items.find(item=>item.issue===key)
    if(row?.state==='completed' && (await api(admin,path+'routing')).recent.some(r=>r.issue===key&&['skipped','review'].includes(r.status))){
      assert.equal(row.route,'remote')
      return
    }
    await delay(300)
  }
  assert.fail('Timed out waiting for the synthetic issue')
}

try{
  const admin=await request.newContext()
  await api(admin,'login','POST',{user:'admin',password:secret})
  stage='fresh simulator and routing policy'
  const state=await api(admin,simulator)
  const settings=await api(admin,path+'routing')
  assert(state.webhook && state.issues.length===0)
  assert(!settings.global_enabled && !settings.policy.enabled && !settings.shadow && settings.can_dispatch)
  assert.deepEqual([...settings.fields].sort(),fields)
  const user='desk_'+randomBytes(5).toString('hex')
  const password=randomBytes(24).toString('hex')
  await api(admin,'access/users','POST',{user,password,enabled:true,roles:{LAB:'operator'}})
  const created=await api(admin,simulator,'POST',{action:'create',summary:'VPN unavailable',labels:['vpn'],notify:true})
  const key=created.key
  assert.equal(created.delivery,'sent')
  const readIssue=async(id=key)=>{
    const matches=(await api(admin,simulator)).issues.filter(item=>item.key===id)
    assert.equal(matches.length,1)
    return matches[0]
  }
  stage='first decision'
  await waitForDecision(admin,key)
  const original=await readIssue()
  assert.equal(original.version,1)
  assert.equal(original.outputs,null)
  assert.equal(original.automation,null)

  stage='administrator sees all restrictions and keeps the selected route'
  const adminPage=await browser.newPage({storageState:await admin.storageState(),viewport:{width:1366,height:850}})
  adminPage.setDefaultTimeout(7500)
  adminPage.on('dialog',dialog=>dialog.accept())
  const adminButton=name=>adminPage.getByRole('button',{name,exact:true})
  await adminPage.goto(base+'/workspace')
  await adminPage.locator('.picker select').selectOption('LAB')
  await adminButton('Duty desk').click()
  const card=adminPage.getByTestId('desk-detail')
  await card.getByRole('combobox').selectOption('invoice')
  await adminButton('Preview route').click()
  const restrictions=adminPage.getByTestId('desk-blockers')
  await restrictions.waitFor()
  assert.match(await restrictions.innerText(),/Manual dispatch.*LAB/)
  assert.match(await restrictions.innerText(),/Global writes/)
  assert.equal(await adminButton('Confirm route').getAttribute('aria-describedby'),'dispatch-status')
  await adminPage.locator('[data-theme-picker]').selectOption('dark')
  await adminButton('RU').click()
  await adminPage.setViewportSize({width:390,height:844})
  assert.match(await restrictions.innerText(),/ручная отправка/)
  assert(await adminPage.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
  const modal=adminPage.getByRole('dialog')
  await adminPage.getByTestId('desk-settings').click()
  await modal.getByLabel('Разрешить ручную отправку').waitFor()
  assert(await modal.evaluate(el=>el.scrollWidth<=el.clientWidth))
  await adminPage.keyboard.press('Escape')
  await modal.waitFor({state:'hidden'})
  await restrictions.waitFor()
  assert((await card.innerText()).includes(key+' → invoice'))
  await adminPage.setViewportSize({width:1366,height:850})
  await adminButton('EN').click()
  await adminPage.getByTestId('desk-settings').click()
  await modal.getByLabel('Allow manual dispatch').check()
  for(const field of fields)await modal.getByLabel(field,{exact:true}).check()
  await adminButton('Save routing').click()
  await modal.locator('form[data-settings-dirty=false]').waitFor()
  await adminButton('Back to '+key).click()
  await restrictions.waitFor()
  assert(!(await restrictions.innerText()).includes('Manual dispatch'))
  assert.match(await restrictions.innerText(),/Global writes/)
  assert((await card.innerText()).includes(key+' → invoice'))
  assert.deepEqual(await readIssue(),original)
  await adminPage.close()
  const saved=await api(admin,path+'routing')
  assert.equal(saved.policy.manual,true)
  assert.equal(saved.policy.enabled,false)

  stage='operator login'
  const page=await browser.newPage({viewport:{width:1440,height:960}})
  page.setDefaultTimeout(15000)
  const errors=[]
  page.on('pageerror',e=>errors.push(e.name))
  const button=(area,name)=>area.getByRole('button',{name,exact:true})
  const nav=page.locator('.tabs')
  const panel=page.getByTestId('desk')
  const control=name=>button(panel,name)
  const row=panel.locator('[data-testid="desk-item"][data-issue="'+key+'"]')
  const filter=panel.getByRole('combobox',{name:'Issue status',exact:true})
  const invoke=async(endpoint,method,trigger)=>{
    const [res]=await Promise.all([
      page.waitForResponse(r=>r.url()===base+'/api/'+endpoint && r.request().method()===method),
      trigger()
    ])
    assert.equal(res.status(),200,endpoint+' returned HTTP '+res.status())
    return res
  }
  await page.goto(base+'/workspace')
  await page.getByLabel('Username',{exact:true}).fill(user)
  await page.getByLabel('Password',{exact:true}).fill(password)
  await button(page,'Sign in').click()
  await nav.waitFor()
  stage='operator permissions'
  assert.deepEqual((await api(page.request,'session')).roles,{LAB:'operator'})
  for(const name of ['Access','Jira simulator','Routing','Connections'])assert.equal(await button(nav,name).count(),0)
  await api(page.request,'projects/STD/desk','GET',undefined,403)
  await api(page.request,simulator,'GET',undefined,403)
  await api(page.request,'routing/global','PUT',{enabled:true},403)
  const refreshDesk=async()=>{
    await button(nav,'Check issue').click()
    await panel.waitFor({state:'hidden'})
    const response=await invoke(desk,'GET',()=>button(nav,'Duty desk').click())
    await panel.waitFor()
    return response.json()
  }
  const choose=async status=>{
    await filter.selectOption(status)
    await row.click()
    await panel.getByTestId('desk-detail').getByText(key,{exact:false}).first().waitFor()
  }
  const preview=async()=>{
    await panel.getByRole('combobox',{name:'Route',exact:true}).selectOption('remote')
    await control('Preview route').click()
    const preview=panel.getByTestId('desk-preview')
    await preview.waitFor()
    for(const text of [...fields,...Object.values(outputs)])assert((await preview.innerText()).includes(text))
    await control('Confirm route').waitFor()
  }

  stage='global write stop'
  await panel.waitFor()
  assert.equal(await button(nav,'Duty desk').getAttribute('aria-pressed'),'true')
  await panel.getByTestId('desk-policy').waitFor()
  await choose('open')
  const blocked=await api(page.request,desk)
  assert.equal(blocked.blocked,'writes_disabled')
  const payload={issue:key,version:1,route:'remote',revision:blocked.revision,policy_revision:blocked.policy_revision}
  await preview()
  const blockers=panel.getByTestId('desk-blockers')
  await blockers.waitFor()
  assert((await blockers.innerText()).includes('Global writes'))
  assert.equal(await panel.getByTestId('desk-settings').count(),0)
  assert(await control('Confirm route').isDisabled())
  await api(page.request,desk+'/dispatch','POST',payload,403)
  await control('Cancel').click()
  assert.deepEqual(await readIssue(),original)

  stage='defer and restore'
  async function defer(deferred){
    const res=await invoke(desk+'/defer','POST',()=>control(deferred?'Defer':'Return to queue').click())
    assert.equal((await res.json()).deferred,deferred)
    const list=await api(page.request,desk)
    assert.equal(list.items.find(i=>i.issue===key)?.status,deferred?'deferred':'open')
  }
  await defer(true)
  await row.waitFor({state:'hidden'})

  try{
    stage='deferred issue blocked with global writes enabled'
    await api(admin,'routing/global','PUT',{enabled:true})
    const held=await refreshDesk()
    assert(!held.blocked)
    await choose('deferred')
    await control('Return to queue').waitFor()
    assert.equal(await control('Preview route').count(),0)
    await api(page.request,desk+'/dispatch','POST',payload,409)
    assert.deepEqual(await readIssue(),original)
    await defer(false)
    await control('Preview route').waitFor()
    assert.deepEqual(await readIssue(),original)

    stage='enable manual dispatch'
    const open=await refreshDesk()
    assert(!open.blocked)
    assert.equal(open.items.find(i=>i.issue===key)?.status,'open')
    await choose('open')
    await preview()
    assert.equal(await blockers.count(),0)
    assert(await control('Confirm route').isEnabled())
    assert.deepEqual(await readIssue(),original)
    stage='confirm operator dispatch'
    const response=await invoke(desk+'/dispatch','POST',()=>control('Confirm route').click())
    const receipt=await response.json()
    assert.deepEqual(response.request().postDataJSON(),payload)
    assert.equal(receipt.issue,key)
    assert.equal(receipt.status,'applied')
    assert.equal(receipt.route,'remote')
    assert.equal(receipt.version,2)
    assert.equal(receipt.transition,'dispatch')
    assert.equal(receipt.commented,false)
    assert.deepEqual([...receipt.fields].sort(),fields)
    const result=panel.getByTestId('desk-result')
    await result.waitFor()
    const text=await result.innerText()
    for(const value of [key,'remote',...fields])assert(text.includes(value))
    stage='verify actual simulator fields'
    const updated=await readIssue()
    assert.equal(updated.version,2)
    assert.deepEqual(updated.outputs,outputs)
    assert.equal(updated.automation.transition,'dispatch')
    assert.equal(updated.automation.operation,receipt.operation)
    assert.deepEqual([...updated.automation.applied].sort(),fields)
    assert.equal(updated.automation.commented,false)
    stage='verify no duplicate writes'
    await api(page.request,desk+'/dispatch','POST',payload,409)
    await api(admin,simulator,'POST',{action:'replay',key,notify:true})
    assert(await control('Next issue').isDisabled())
    const done=await refreshDesk()
    const rows=done.items.filter(i=>i.issue===key)
    assert.equal(rows.length,1)
    assert.equal(rows[0].status,'dispatched')
    assert.equal(rows[0].manual,true)
    await choose('dispatched')
    assert.equal(await control('Confirm route').count(),0)
    await page.setViewportSize({width:390,height:844})
    await page.evaluate(()=>document.fonts.ready)
    assert(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth))
    assert.deepEqual(await readIssue(),updated)

    stage='mislabelled payment issue'
    const second=await api(admin,simulator,'POST',{
      action:'create',summary:'Invoice payment missing after bank transfer',labels:['vpn'],notify:true
    })
    assert.equal(second.delivery,'sent')
    await waitForDecision(admin,second.key)
    const before=await readIssue(second.key)
    assert.equal(before.version,1)
    assert.equal(before.outputs,null)
    assert.equal(before.automation,null)

    stage='open specific issue from Processing'
    await page.setViewportSize({width:1440,height:960})
    await button(nav,'Processing').click()
    const entry=page.locator('details[data-issue="'+second.key+'"]')
    await entry.locator('summary').click()
    const incoming=await invoke(desk,'GET',()=>button(entry,'Open in duty desk').click())
    const queue=await incoming.json()
    assert(!queue.blocked)
    const candidate=queue.items.find(i=>i.issue===second.key)
    assert.equal(candidate.status,'open')
    assert.equal(candidate.route,'remote')
    await panel.getByTestId('desk-detail').getByText(second.key,{exact:true}).waitFor()
    const route=panel.getByRole('combobox',{name:'Route',exact:true})
    await control('Preview route').waitFor()
    await page.waitForFunction(()=>document.querySelector('[data-testid="desk-detail"] select:enabled')?.value==='remote')
    await route.selectOption('invoice')
    await page.locator('[data-theme-picker]').selectOption('dark')
    assert.equal(await route.inputValue(),'invoice')

    stage='reject stale issue, project and policy revisions'
    const corrected={issue:second.key,version:candidate.version,route:'invoice',
      revision:queue.revision,policy_revision:queue.policy_revision}
    for(const field of ['version','revision','policy_revision']){
      await api(page.request,desk+'/dispatch','POST',{...corrected,[field]:corrected[field]-1},409)
    }
    assert.deepEqual(await readIssue(second.key),before)

    stage='Russian mobile preview of corrected invoice route'
    await page.setViewportSize({width:390,height:844})
    await button(page,'RU').click()
    assert.equal(await button(nav,'Дежурство').getAttribute('aria-pressed'),'true')
    assert.equal(await panel.getByRole('combobox',{name:'Маршрут',exact:true}).inputValue(),'invoice')
    await control('Проверить маршрут').click()
    const invoice={customfield_101:'finance',customfield_102:'invoice'}
    const review=panel.getByTestId('desk-preview')
    await review.waitFor()
    const previewText=await review.innerText()
    for(const value of [second.key,...fields,...Object.values(invoice)])assert(previewText.includes(value))
    assert.deepEqual((await review.locator('dd').allInnerTexts()).sort(),Object.values(invoice).sort())
    async function checkMobile(){
      for(const width of [390,320]){
        await page.setViewportSize({width,height:844})
        await page.evaluate(()=>document.fonts.ready)
        assert(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth))
      }
    }
    await checkMobile()
    assert.deepEqual(await readIssue(second.key),before)

    stage='Russian mobile confirmation and simulator verification'
    const change=await invoke(desk+'/dispatch','POST',()=>control('Подтвердить маршрут').click())
    assert.deepEqual(change.request().postDataJSON(),corrected)
    const applied=await change.json()
    assert.equal(applied.status,'applied')
    assert.equal(applied.route,'invoice')
    assert.equal(applied.issue,second.key)
    await result.waitFor()
    const confirmation=await result.innerText()
    for(const value of ['Передана',second.key,'invoice',...fields])assert(confirmation.includes(value))
    await checkMobile()
    const paid=await readIssue(second.key)
    assert.equal(paid.version,2)
    assert.deepEqual(paid.outputs,invoice)
    assert.equal(paid.automation.operation,applied.operation)
    assert.equal(paid.automation.transition,'dispatch')
    assert.equal(paid.automation.commented,false)
    const final=(await api(page.request,desk)).items.find(i=>i.issue===second.key)
    assert.equal(final.status,'dispatched')
    assert.equal(final.route,'invoice')
    assert.equal(final.manual,true)
    assert.deepEqual(await readIssue(),updated)
    assert.deepEqual(errors,[])
  }finally{
    await api(admin,'routing/global','PUT',{enabled:false})
  }
  assert.equal((await api(admin,path+'routing')).global_enabled,false)
  await admin.dispose()
  console.log('Duty desk LAB operator, access boundaries, write stop, defer, restore, confirmed fields duplicate protection, Processing, stale revisions and mobile RU override OK')
}catch(error){
  // Do not include form values, request payloads or issue text in failure output.
  const frame=error.stack?.split('\n').find(line=>line.includes('desk.mjs:'))?.trim()??''
  throw new Error('Desk check failed at '+stage+' ('+error.name+') '+frame)
}finally{await browser.close()}
