// Run from deploy/check_operations.py on the temporary STD project only.
import {chromium} from 'playwright-core'
import {randomBytes} from 'node:crypto'
import assert from 'node:assert/strict'

const port=Number(process.env.ARIADNE_TEST_PORT)
const secret=process.env.ARIADNE_ADMIN_PASSWORD
const marker=process.env.ARIADNE_MOCK_MARKER
delete process.env.ARIADNE_ADMIN_PASSWORD
delete process.env.ARIADNE_MOCK_MARKER
assert(port>10000 && secret && marker)
const base='http://127.0.0.1:'+port
const browser=await chromium.launch({channel:'chrome',headless:true})
let stage='audit'
try {
  const page=await browser.newPage({viewport:{width:1440,height:1000}})
  const errors=[]
  page.on('pageerror',err=>errors.push(err.name))
  page.setDefaultTimeout(12000)
  const button=name=>page.getByRole('button',{name,exact:true})
  const tab=name=>page.locator('.tabs').getByRole('button',{name,exact:true})
  async function login(user,password){
    await page.getByLabel('Username').fill(user)
    await page.getByLabel('Password').fill(password)
    await button('Sign in').click()
    await page.locator('.tabs').waitFor()
  }
  await page.goto(base+'/workspace')
  await login('admin',secret)
  if(await page.locator('.picker select').inputValue()!=='STD')await page.locator('.picker select').selectOption('STD')
  await tab('Audit').click()
  await page.getByRole('combobox',{name:'Category'}).selectOption('settings')
  await button('Apply filters').click()
  const changed=page.locator('details').filter({hasText:'Changed sections'}).first()
  await changed.locator('summary').click()
  await changed.getByText(/Training JQL.*Related issues/).waitFor()
  const [file]=await Promise.all([page.waitForEvent('download'),button('Export filtered JSON').click()])
  const chunks=[]
  for await (const chunk of await file.createReadStream())chunks.push(chunk)
  const body=Buffer.concat(chunks).toString('utf8')
  assert(!body.includes(marker) && !body.includes('customfield_99999') && !body.includes('audit_probe_'))
  const entries=JSON.parse(body)
  assert(entries.every(r=>r.category==='settings'))
  assert(entries.some(r=>r.details.changed_sections?.join(',')==='training_jql,search'))
  console.log('Chrome audit screen and filtered JSON export OK')
  const roles={
    viewer:[],operator:['Check issue','Duty desk','Processing','Review'],
    project_admin:['Profile','YAML'],ml_engineer:['Automation']
  }
  const auditOnly=process.argv.includes("--audit-only")
  for(const [role,extra] of Object.entries(auditOnly?{}:roles)){
    stage=role
    const user='ui_'+randomBytes(6).toString('hex')
    const password=randomBytes(24).toString('hex')
    const setAccount=async enabled=>{
      const response=await page.request.post(base+'/api/access/users',{headers:{'X-Ariadne':'1'},
        data:{user,enabled,roles:{STD:role},password:enabled?password:undefined}})
      assert.equal(response.status(),200)
    }
    await setAccount(true)
    await button('Sign out').click()
    await login(user,password)
    const actual=await page.locator('.tabs button').allTextContents()
    assert.deepEqual(actual.map(s=>s.trim()).sort(),['Models','Analytics',...extra].sort())
    await tab('Models').click()
    assert.equal(await button('Train models').count(),Number(role==='ml_engineer'))
    if(role==='ml_engineer'){
      const denied=[]
      page.on('request',req=>{if(req.url().includes('/schedules/'))denied.push(req.method())})
      await tab('Automation').click()
      const mode=page.getByRole('combobox',{name:'Index update mode'})
      await mode.waitFor()
      assert.equal(await button('Run now').count(),0)
      assert.equal(await button('Save schedule').count(),0)
      await Promise.all([page.waitForResponse(r=>r.request().method()==='PUT' && r.url().endsWith('/index') && r.ok()),mode.selectOption('events')])
      await page.getByText('Follow issue changes without scheduled reconciliation.',{exact:true}).waitFor()
      assert.equal(await mode.inputValue(),'events')
      assert.deepEqual(denied,[])
    }
    await button('Sign out').click()
    await login('admin',secret)
    await setAccount(false)
  }
  assert.deepEqual(errors,[])
  if(!auditOnly)console.log('Chrome role navigation and engineer index control OK')
} catch(error) {
  throw new Error('Role check failed at '+stage+' ('+error.name+') '+error.stack?.split('\n').find(line=>line.includes('roles.mjs:'))?.trim())
} finally { await browser.close() }
