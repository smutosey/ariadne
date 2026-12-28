// Fresh disposable hybrid Compose only. Temporarily enables global writes and mutates LAB.
import {chromium} from 'playwright-core'
import assert from 'node:assert/strict'

const password=process.env.ARIADNE_ADMIN_PASSWORD
delete process.env.ARIADNE_ADMIN_PASSWORD
assert(password)
const base='http://127.0.0.1:'+Number(process.env.ARIADNE_TEST_PORT||8787)
const browser=await chromium.launch({channel:'chrome',headless:true})
try {
  const page=await browser.newPage({viewport:{width:1440,height:1000}})
  page.setDefaultTimeout(15000)
  page.on('dialog',d=>d.accept())
  const errors=[]
  page.on('pageerror',e=>errors.push(e.name))
  const path='projects/LAB/'
  const headers={'X-Ariadne':'1'}
  const panel=page.locator('.routing')
  const tab=name=>page.locator('.tabs').getByRole('button',{name,exact:true}).click()
  const button=name=>panel.getByRole('button',{name,exact:true}).click()
  const checkbox=name=>panel.getByRole('checkbox',{name,exact:true}).check()
  async function invoke(endpoint,method,click) {
    const [response]=await Promise.all([
      page.waitForResponse(r=>r.url()===base+'/api/'+endpoint && r.request().method()===method),click()
    ])
    assert.equal(response.status(),200,endpoint)
    return response.json()
  }
  async function create(notify) {
    const response=await page.request.post(base+'/api/'+path+'simulator',{headers,
      data:{action:'create',summary:'VPN unavailable',labels:['vpn'],notify}})
    assert.equal(response.status(),200)
    const result=await response.json()
    if(notify) assert.equal(result.delivery,'sent')
    return result.key
  }
  async function issue(key) {
    const response=await page.request.get(base+'/api/'+path+'simulator',{headers})
    assert.equal(response.status(),200)
    return (await response.json()).issues.find(item=>item.key===key)
  }
  await page.goto(base+'/workspace')
  await page.getByLabel('Username').fill('admin')
  await page.getByLabel('Password').fill(password)
  await page.getByRole('button',{name:'Sign in'}).click()
  await page.locator('.picker select').selectOption('LAB')
  const start=await invoke(path+'routing','GET',()=>tab('Routing'))
  assert(!start.global_enabled&&!start.policy.enabled&&!start.shadow&&start.can_dispatch)
  const draft=await create(false)
  await checkbox('Enable project routing')
  await panel.getByRole('combobox',{name:'Mode',exact:true}).selectOption('auto')
  for(const field of start.fields) await checkbox(field)
  await checkbox('remote')
  await panel.getByLabel('Issue key').fill(draft)
  const preview=()=>invoke(path+'routing/preview','POST',()=>button('Preview actions'))
  assert.equal((await preview()).reason,'writes_disabled')
  let stopped=false
  try {
    await invoke('routing/global','PUT',()=>button('Enable global writes'))
    const plan=await preview()
    assert.equal(plan.status,'planned')
    assert.equal(plan.transition,'dispatch')
    assert.equal(plan.route,'remote')
    assert.equal((await issue(draft)).version,1)
    await panel.getByRole('status').getByText(draft,{exact:true}).waitFor()
    const saved=await invoke(path+'routing','PUT',()=>button('Save routing'))
    assert.equal(saved.policy.transitions.remote,'dispatch')
    const key=await create(true)
    for(let i=0;i<60 && !(await issue(key)).automation;i++) await page.waitForTimeout(500)
    const updated=await issue(key)
    assert.equal(updated.automation?.transition,'dispatch')
    assert.deepEqual(updated.outputs,{customfield_101:'access',customfield_102:'tunnel'})
    await invoke('routing/global','PUT',()=>button('Stop all writes'))
    stopped=true
    await panel.getByText('Global writes stopped',{exact:true}).waitFor()
    await invoke(path+'routing','GET',()=>button('Refresh'))
    await panel.locator('.history .outcome').filter({hasText:key}).getByText('applied',{exact:true}).first().waitFor()
    await page.setViewportSize({width:390,height:844})
    assert(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth))
    await tab('Jira simulator')
    const simulator=page.locator('.simulator')
    await simulator.getByText(key,{exact:true}).first().click()
    await simulator.locator('.applied').getByText('Dispatched',{exact:true}).waitFor()
    assert.deepEqual(errors,[])
    console.log('Routing draft, global stop, dispatch, simulator and mobile layout OK')
  } finally {
    if(!stopped) {
      const stop=await page.request.put(base+'/api/routing/global',{headers,data:{enabled:false}})
      assert.equal(stop.status(),200)
    }
  }
} finally {await browser.close()}
