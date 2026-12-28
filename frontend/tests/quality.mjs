// Disposable CPU installation only. Replaces the active model and candidate in STD.
import assert from 'node:assert/strict'
import {chromium} from 'playwright-core'

const password=process.env.ARIADNE_ADMIN_PASSWORD
delete process.env.ARIADNE_ADMIN_PASSWORD
assert(password)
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
  const train=p=>project('/train',{revision:p.revision,include_qwen:false})
  const first=await train(await project())
  const active=await project('/activate',{revision:first.revision,model:'Char TF-IDF'})
  const result=await train(active)
  assert(result.candidate && result.active_report.name==='Char TF-IDF')
  await page.reload()
  await picker.selectOption('STD')
  await page.locator('.tabs').getByRole('button',{name:'Models',exact:true}).click()
  const panel=page.locator('.quality')
  const select=panel.getByLabel('Inspect report')
  await select.waitFor()
  const all=[...result.models,result.active_report]
  assert.equal(await select.locator('option').count(),all.length)
  for(const [i,m] of all.entries()){
    await select.selectOption({index:i})
    const row=panel.locator('tr.chosen')
    assert((await row.innerText()).includes(m.name))
    assert((await row.innerText()).includes(i===all.length-1?'Active':'Candidate'))
    assert.equal(await panel.locator('.classes tbody tr').count(),m.quality.classes.length)
    await panel.getByText('Validation only',{exact:true}).first().waitFor()
    for(const c of m.cutoffs){
      const cut=panel.locator('.cutoffs tbody tr').filter({has:page.getByRole('rowheader',{name:c.id,exact:true})})
      assert((await cut.innerText()).includes(c.normal.toFixed(3)))
      assert((await cut.innerText()).includes(c.raised.toFixed(3)))
    }
  }
  await page.locator('details.relevance summary').click()
  await page.locator('details.relevance select').first().waitFor()
  const editor=page.locator('details.relevance')
  const box=editor.getByRole('checkbox').first()
  const prior=await box.isChecked()
  await box.setChecked(!prior)
  await editor.getByRole('button',{name:'Save labels'}).click()
  await editor.getByRole('status').waitFor()
  const saved=await project('/relevance')
  const id=await editor.locator('select').inputValue()
  const reference=await editor.locator('.examples strong').first().textContent()
  assert.equal((saved.pairs[id]??[]).includes(reference),!prior)
  await box.setChecked(prior)
  const [reset]=await Promise.all([page.waitForResponse(r=>r.url().endsWith('/relevance')&&r.request().method()==='PUT'),editor.getByRole('button',{name:'Save labels'}).click()])
  assert.equal(reset.status(),200)
  await page.setViewportSize({width:390,height:844})
  await page.locator('.language button[lang="ru"]').click()
  await panel.getByText('Качество моделей',{exact:true}).waitFor()
  assert(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth))
  assert.deepEqual(errors,[])
  assert.equal((await project()).revision,result.revision)
  console.log('Candidate and active reports, cutoffs, advisory status, pair editor and mobile Russian layout OK')
} finally {
  await browser.close()
}
