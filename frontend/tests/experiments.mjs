// Disposable CPU installation only. Replaces the active model and candidate in STD.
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
  const area=page.locator('.experiments')
  const settings=area.getByRole('combobox',{name:'Training settings'})
  await settings.selectOption({label:'Advanced settings'})
  await area.getByLabel('Confidence quantile').fill('0.4')
  await area.getByLabel('Hybrid TF-IDF').check()
  await settings.selectOption({label:'Default settings'})
  await settings.selectOption({label:'Advanced settings'})
  assert.equal(await area.getByLabel('Confidence quantile').inputValue(),'0.4')
  await area.getByText('Cross-project experiment',{exact:true}).click()
  await area.getByRole('combobox',{name:'Source project'}).selectOption('LAB')
  await area.getByRole('combobox',{name:/LAB . signin/}).selectOption('network')
  await area.getByRole('button',{name:'Compare training sets'}).click()
  await area.getByText('Added examples',{exact:false}).waitFor()
  await area.getByRole('button',{name:'Train candidate'}).click()
  await area.getByText(/Confidence quantile 0.4/).waitFor()
  await project('/simulator',{action:'create',summary:'Distinct VPN case '+Date.now(),labels:[],outputs:{components:['net']},resolved:true,notify:false})
  await area.getByRole('combobox',{name:'Challenger'}).selectOption('Hybrid TF-IDF')
  await area.getByRole('button',{name:'Compare on new issues'}).click()
  await area.locator('.meta strong').filter({hasText:'Paired test'}).waitFor()
  assert.equal(await area.locator('article').count(),2)
  await area.getByText('Route evidence').first().click()
  await area.getByText('Too few predictions',{exact:false}).first().waitFor()
  await page.reload()
  await picker.selectOption('STD')
  await page.locator('.tabs').getByRole('button',{name:'Models',exact:true}).click()
  await area.locator('.meta strong').filter({hasText:'Paired test'}).waitFor()
  await area.getByRole('combobox',{name:'Run history'}).selectOption({index:1})
  await area.getByRole('button',{name:'Reuse TF-IDF settings'}).click()
  assert.equal(await area.getByLabel('Confidence quantile').inputValue(),'0.4')
  for(const width of [320,390,768,1440]){
    await page.setViewportSize({width,height:820})
    assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
  }
  assert.deepEqual(errors,[])
  console.log('Advanced mode, pooling, training, paired evaluation, history and responsive layout OK')
} finally { await browser.close() }
