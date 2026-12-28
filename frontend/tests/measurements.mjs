// Run after deploy/check_analytics.py on disposable LAB only.
import assert from 'node:assert/strict'
import {chromium} from 'playwright-core'

const password=process.env.ARIADNE_ADMIN_PASSWORD
delete process.env.ARIADNE_ADMIN_PASSWORD
assert(password)
const base='http://127.0.0.1:'+Number(process.env.ARIADNE_TEST_PORT||8787)
const browser=await chromium.launch({channel:'chrome',headless:true})
try{
  const page=await browser.newPage({viewport:{width:1440,height:1000}})
  const errors=[]
  page.setDefaultTimeout(10000)
  page.on('pageerror',e=>errors.push(e.name))
  page.on('dialog',d=>d.accept())
  const tab=name=>page.locator('.tabs').getByRole('button',{name,exact:true}).click()
  const send=async(path,action)=>{
    const [response]=await Promise.all([
      page.waitForResponse(r=>r.url().endsWith('/LAB/'+path)&&r.request().method()==='PUT'),action()
    ])
    assert.equal(response.status(),200)
    return response.json()
  }
  await page.goto(base+'/workspace')
  await page.getByLabel('Username').fill('admin')
  await page.getByLabel('Password').fill(password)
  await page.getByRole('button',{name:'Sign in'}).click()
  await page.locator('.picker select').selectOption('LAB')
  await tab('Analytics')
  const panel=page.locator('.impact')
  const button=name=>panel.getByRole('button',{name,exact:true}).click()
  await panel.getByText('No estimate',{exact:true}).waitFor()
  await button('Edit measurements')
  for(const [name,value] of [['Mean before (seconds)','180'],['Mean after (seconds)','60'],
    ['Sample size before','20'],['Sample size after','25']]){
    await panel.getByLabel(name).fill(value)
  }
  await panel.getByRole('checkbox').check()
  await send('analytics/measurements',()=>button('Save measurements'))
  await panel.locator('.estimate strong').filter({hasText:'2 min'}).waitFor()
  if(process.env.ARIADNE_CAPTURE)await page.screenshot({path:'.local/analytics.png',fullPage:true})
  await button('Edit measurements')
  await send('analytics/measurements',()=>button('Clear measurements'))
  await panel.getByText('No estimate',{exact:true}).waitFor()
  await tab('Review')
  const policy=page.locator('.review-policy')
  await policy.locator('summary').click()
  for(const mode of ['selective','all']){
    await policy.locator('select').selectOption(mode)
    const result=await send('feedback/policy',()=>policy.getByRole('button',{name:'Save review policy'}).click())
    assert.equal(result.mode,mode)
    await policy.getByRole('status').waitFor()
  }
  assert.deepEqual(errors,[])
  console.log('Measurements saved, estimated and cleared. Review policy restored to all.')
}finally{await browser.close()}
