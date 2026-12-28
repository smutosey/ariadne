// Disposable CPU Compose only. Creates DESK, an operator and a synthetic issue.
import {chromium} from 'playwright-core'
import {randomBytes} from 'node:crypto'
import {setTimeout as delay} from 'node:timers/promises'
import assert from 'node:assert/strict'

const port=Number(process.env.ARIADNE_TEST_PORT)
const secret=process.env.ARIADNE_ADMIN_PASSWORD
delete process.env.ARIADNE_ADMIN_PASSWORD
const disposable=/^ariadne-check-[0-9a-f]{16}$/.test(process.env.ARIADNE_TEST_PROJECT??'')
assert(secret && Number.isInteger(port) && port>0 && port<=65535 && port!==8787 && (disposable || port>10000))
const base='http://127.0.0.1:'+port
const path='projects/DESK'
const browser=await chromium.launch({channel:'chrome',headless:true})
let stage='login'
try {
  const page=await browser.newPage({viewport:{width:1440,height:1000}})
  page.setDefaultTimeout(20000)
  const errors=[]
  page.on('pageerror',e=>errors.push(e.name))
  page.on('dialog',d=>d.accept())
  const button=name=>page.getByRole('button',{name,exact:true})
  const tab=name=>page.locator('.tabs').getByText(name,{exact:true}).click()
  const label=name=>['Jira project','DESK role','Issue','Proposed route'].includes(name)
    ? page.getByRole('combobox',{name,exact:true})
    : page.getByLabel(name,{exact:true})
  async function submit(endpoint,trigger,method='POST'){
    stage=endpoint
    const [response]=await Promise.all([
      page.waitForResponse(r=>r.url()===base+'/api/'+endpoint && r.request().method()===method),
      trigger()
    ])
    assert.equal(response.status(),200)
    return response.json()
  }
  async function login(user,password,ru=false){
    await label(ru?'Имя пользователя':'Username').fill(user)
    await label(ru?'Пароль':'Password').fill(password)
    await button(ru?'Войти':'Sign in').click()
    await page.locator('.tabs').waitFor()
  }
  const post=(endpoint,data)=>page.request.post(base+'/api/'+endpoint,{data,headers:{'X-Ariadne':'1'}})
  await page.goto(base+'/workspace')
  await login('admin',secret)
  stage='setup'
  await tab('New project')
  await label('Jira project').selectOption('DESK')
  const history=await submit('setup/preview',()=>button('Preview history').click())
  assert.equal(history.classes.length,2)
  for(const [i,row] of history.classes.entries()){
    await label('Route ID '+(i+1)).fill(row.outputs.components[0]==='net'?'network':'billing')
  }
  await submit(path,()=>button('Create project').click(),'GET')
  await tab('Models')
  const trained=await submit(path+'/train',()=>button('Train models').click())
  const index=trained.models.findIndex(m=>m.name==='Char TF-IDF')
  assert(index>=0)
  const active=await submit(path+'/activate',()=>button('Activate').nth(index).click())
  assert.equal(active.model,'Char TF-IDF')
  const operator='journey_'+randomBytes(4).toString('hex')
  const password=randomBytes(24).toString('hex')
  stage='operator setup'
  await tab('Access')
  await label('Account name').fill(operator)
  await label('Password').fill(password)
  await label('DESK role').selectOption('operator')
  await submit('access/users',()=>button('Create account').click())
  await tab('Jira simulator')
  const sim=page.locator('.simulator')
  await sim.getByLabel('Summary').fill('VPN connection times out')
  const issue=await submit(path+'/simulator',()=>sim.getByRole('button',{name:'Create issue',exact:true}).click())
  assert.equal(issue.delivery,'sent')
  stage='wait for first decision'
  const deadline=Date.now()+30000
  while(true){
    const inbox=await page.request.get(base+'/api/'+path+'/inbox',{headers:{'X-Ariadne':'1'}})
    assert.equal(inbox.status(),200)
    const row=(await inbox.json()).items.find(r=>r.issue===issue.key)
    if(row?.decision){assert.equal(row.route,'network');break}
    assert(Date.now()<deadline)
    await delay(350)
  }
  await button('Sign out').click()
  await login(operator,password)
  stage='operator permissions'
  await tab('Models')
  await page.getByText('Char TF-IDF',{exact:true}).first().waitFor()
  assert.equal(await button('Activate').count(),0)
  assert.equal(await button('Train models').count(),0)
  assert.equal((await post(path+'/activate',{revision:active.revision,model:'Word TF-IDF'})).status(),403)
  await tab('Check issue')
  // A historical example must never redirect feedback to another inbox item.
  stage='historical issue guard'
  await label('Issue key').fill(history.sample[0])
  await submit(path+'/check',()=>page.locator('form button[type=submit]').click())
  await button('Suggest a correction').click()
  await page.getByText('This issue is missing from the inbox. Refresh or choose another issue.').waitFor()
  assert.equal(await label('Issue').inputValue(),history.sample[0])
  assert(await label('Proposed route').isDisabled())
  assert(await button('Submit for review').isDisabled())
  await tab('Check issue')
  const result=await submit(path+'/check',()=>page.locator('.inbox').getByRole('button',{name:issue.key,exact:true}).click())
  assert.equal(result.route,'network')
  assert(result.similar.length>0 && result.similar.every(r=>r.id.startsWith('DESK-')&&r.id!==issue.key))
  await page.locator('li .key').filter({hasText:result.similar[0].id}).first().waitFor()
  stage='correction handoff'
  await button('Suggest a correction').click()
  await label('Proposed route').selectOption('billing')
  assert.equal(await label('Issue').inputValue(),issue.key)
  assert.equal(await label('Original route').inputValue(),'network')
  // Intentionally propose an incorrect label. An admin must reject it below.
  await submit(path+'/feedback',()=>button('Submit for review').click())
  const record=page.locator('.record').filter({hasText:issue.key+' → billing'})
  await record.getByText(/pending/).waitFor()
  await page.getByText('Correction saved in Ariadne.',{exact:false}).waitFor()
  assert(await label('Proposed route').isDisabled())
  assert.equal(await button('Accept').count(),0)
  assert.equal(await button('Reject').count(),0)
  stage='mobile Russian login'
  await button('Sign out').click()
  await label('Username').waitFor()
  await page.setViewportSize({width:390,height:844})
  await button('RU').click()
  await page.reload()
  await login(operator,password,true)
  await tab('Правки')
  await record.getByText(/На согласовании/).waitFor()
  for(const width of [390,320]){
    await page.setViewportSize({width,height:844})
    assert(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth))
  }
  stage='administrator review'
  await button('Выйти').click()
  await label('Имя пользователя').waitFor()
  await button('EN').click()
  await page.setViewportSize({width:1440,height:1000})
  await login('admin',secret)
  await page.locator('.picker select').selectOption('DESK')
  await tab('Review')
  await record.getByRole('button',{name:'Reject',exact:true}).click()
  await record.getByText(/rejected/).waitFor()
  const original=await page.request.get(base+'/api/'+path+'/results/'+issue.key,{headers:{'X-Ariadne':'1'}})
  assert.equal(original.status(),200)
  assert.equal((await original.json()).route,'network')
  const profile=await page.request.get(base+'/api/'+path,{headers:{'X-Ariadne':'1'}})
  assert.equal((await profile.json()).model,active.model)
  assert.equal(errors.length,0)
  console.log('DESK setup, model, simulator, operator permissions, related issues, pending correction, mobile RU login and rejection OK')
} catch(error) {
  // Browser errors may include form values and issue text.
  throw new Error('Journey failed at '+stage+' ('+error.name+') '+error.stack?.split('\n').find(line=>line.includes('journey.mjs:'))?.trim())
} finally { await browser.close() }
