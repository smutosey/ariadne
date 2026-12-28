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
  const mode=page.getByRole('combobox',{name:'Activation mode'})
  const save=page.getByRole('button',{name:'Save activation mode'})
  const action=async(name,route)=>{
    const done=page.waitForResponse(r=>r.url().endsWith('/STD/'+route) && r.request().method()!=='GET')
    await page.getByRole('button',{name,exact:true}).first().click()
    const response=await done
    assert.equal(response.status(),200)
    return response.json()
  }
  if(!(await project()).model){
    await action('Train models','train')
    await action('Activate','activate')
  }
  assert.equal(await mode.inputValue(),'manual')
  await mode.selectOption('auto')
  await page.getByLabel('Minimum accuracy').fill('1')
  await page.getByLabel('Minimum macro F1').fill('1')
  await page.getByLabel('Minimum samples').fill('5')
  await action('Save activation mode','activation')
  await page.reload()
  await picker.selectOption('STD')
  await page.locator('.tabs').getByRole('button',{name:'Models',exact:true}).click()
  assert.equal(await mode.inputValue(),'auto')
  await action('Train models','train')
  await page.getByText('Too few validation examples.',{exact:false}).waitFor()
  await page.getByLabel('Minimum samples').fill('4')
  await action('Save activation mode','activation')
  const result=await action('Train models','train')
  assert.equal(result.model,'Char TF-IDF')
  await page.getByText('Candidate activated automatically.',{exact:false}).waitFor()
  await page.setViewportSize({width:320,height:780})
  assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
  page.on('dialog',d=>d.accept())
  await action('Roll back','rollback')
  await page.waitForFunction(()=>document.querySelector('.promotion select')?.value==='manual')
  assert(await save.isDisabled())
  assert.deepEqual(errors,[])
  console.log('Activation mode, thresholds, reload, automatic selection and mobile rollback OK')
} finally { await browser.close() }
