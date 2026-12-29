// Disposable Qwen installation only. Replaces the active model and candidate in STD.
import assert from 'node:assert/strict'
import {chromium} from 'playwright-core'

const password=process.env.ARIADNE_ADMIN_PASSWORD
delete process.env.ARIADNE_ADMIN_PASSWORD
assert(password && Number(process.env.ARIADNE_TEST_PORT)>10000)
const base='http://127.0.0.1:'+Number(process.env.ARIADNE_TEST_PORT||8787)
const browser=await chromium.launch({channel:'chrome',headless:true})
try {
  const page=await browser.newPage({viewport:{width:1440,height:1000}})
  const errors=[]
  page.on('pageerror',e=>errors.push(e.name))
  page.setDefaultTimeout(15000)
  const project=async(path='',data)=>{
    const r=await page.request.fetch(base+'/api/projects/STD'+path,{
      headers:{'X-Ariadne':'1'},method:data?'POST':'GET',data,timeout:60000
    })
    assert.equal(r.status(),200,path)
    return r.json()
  }
  await page.goto(base+'/workspace')
  await page.getByLabel('Username').fill('admin')
  await page.getByLabel('Password').fill(password)
  await page.getByRole('button',{name:'Sign in'}).click()
  const picker=page.locator('.picker select')
  await picker.waitFor()
  await picker.selectOption('STD')
  await page.locator('.tabs').getByRole('button',{name:'Models',exact:true}).click()
  const mode=page.getByRole('combobox',{name:'Activation mode'})
  const save=page.getByRole('button',{name:'Save activation mode'})
  const action=async(name,route)=>{
    const done=page.waitForResponse(r=>r.url().endsWith('/STD/'+route) && r.request().method()!=='GET',{timeout:60000})
    await page.getByRole('button',{name,exact:true}).first().click()
    const response=await done
    assert.equal(response.status(),200)
    return response.json()
  }
  await mode.selectOption('auto')
  await page.getByLabel('Minimum accuracy').fill('0.01')
  await page.getByLabel('Minimum macro F1').fill('0.01')
  await page.getByLabel('Minimum samples').fill('1')
  const min=page.getByLabel('Training minimum per route (optional)')
  await min.fill('7')
  await action('Save activation mode','activation')
  await page.reload()
  await picker.selectOption('STD')
  await page.locator('.tabs').getByRole('button',{name:'Models',exact:true}).click()
  assert.equal(await min.inputValue(),'7')
  await page.locator('#model-qwen').check()
  await page.locator('.qwen-options summary').click()
  const limit=page.getByRole('combobox',{name:'Qwen example limit per route'})
  await limit.selectOption({label:'1'})
  const result=await action('Train models','train')
  assert.equal(result.evaluation.result,'manual')
  const qwen=result.models.findIndex(m=>m.name===result.qwen_name)
  assert.equal(result.models[qwen].qwen_per_route,1)
  await page.getByLabel('Inspect report').selectOption({index:qwen})
  await page.getByText('Training rows count the full training split',{exact:false}).waitFor()
  const retrieval=page.getByRole('switch',{name:'Retrieve similar examples for Qwen'})
  await retrieval.check()
  assert.equal(await limit.count(),0)
  const neighbors=page.getByRole('combobox',{name:'Similar examples per request'})
  await neighbors.selectOption({label:'3'})
  const trial=await action('Train models','train')
  assert.equal(trial.evaluation.result,'manual')
  const score=trial.models.find(m=>m.name===trial.qwen_name)
  assert.equal(score.qwen_neighbors,3)
  assert.equal(score.qwen_per_route,null)
  assert((await project('/experiments')).runs[0].report.models.some(m=>m.qwen_neighbors===3))
  for (const invalid of [{qwen_neighbors:0},{qwen_neighbors:9},{qwen_per_route:2},{include_qwen:false},{include_lora:true}]) {
    const resp=await page.request.post(base+'/api/projects/STD/train',{
      headers:{'X-Ariadne':'1'},data:{revision:trial.revision,include_qwen:true,qwen_neighbors:2,...invalid}
    })
    assert.equal(resp.status(),400)
  }
  await retrieval.uncheck()
  await limit.selectOption({label:'Installation default'})
  const blocked=await action('Train models','train')
  assert.equal(blocked.evaluation.result,'training_support')
  await page.getByText('A route has too few training examples.',{exact:false}).waitFor()
  assert.equal(await page.locator('.classes tbody tr td:first-of-type').first().textContent(),'6')
  await page.setViewportSize({width:320,height:844})
  await page.locator('.language button[lang="ru"]').click()
  await page.getByText('У одного из маршрутов недостаточно',{exact:false}).waitFor()
  assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
  assert.deepEqual(errors,[])
  console.log('Support threshold, Qwen cap, retrieval, exclusions and mobile RU report OK')
} finally { await browser.close() }
