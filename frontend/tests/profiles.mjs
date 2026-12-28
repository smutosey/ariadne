// Mutates PORT and ATLAS. Use a disposable simulator with both projects unconfigured.
import {chromium} from 'playwright-core'
import assert from 'node:assert/strict'

const port=Number(process.env.ARIADNE_TEST_PORT)
const password=process.env.ARIADNE_ADMIN_PASSWORD
delete process.env.ARIADNE_ADMIN_PASSWORD
assert(password && port>10000)
const base='http://127.0.0.1:'+port
const browser=await chromium.launch({channel:process.env.BROWSER_CHANNEL||'chrome',headless:true})
try {
  const page=await browser.newPage({viewport:{width:1440,height:1000}})
  page.setDefaultTimeout(15000)
  page.on('dialog',dialog=>dialog.accept())
  const errors=[]
  page.on('pageerror',e=>errors.push(e.name))
  const button=name=>page.getByRole('button',{name,exact:true})
  const label=name=>page.getByLabel(name)
  const tab=name=>page.locator('.tabs').getByText(name,{exact:true}).click()
  async function invoke(path,method,trigger,status=200){
    const [response]=await Promise.all([
      page.waitForResponse(r=>r.url()===base+'/api/'+path&&r.request().method()===method),
      trigger()
    ])
    assert.equal(response.status(),status,path)
    if(status===200)return response.json()
  }
  await page.goto(base+'/workspace')
  await label('Username').fill('admin')
  await label('Password').fill(password)
  await button('Sign in').click()
  const saved=new Map()
  for(const key of ['PORT','ATLAS']){
    const standard=key==='PORT'
    const path='projects/'+key
    const fields=standard?['components']:['customfield_731','customfield_842','customfield_963']
    const actions=standard?['connectivity','receivables']:['gateway','settlement']
    await button('New project').click()
    await label('Jira project').selectOption(key)
    const history=await invoke('setup/preview','POST',()=>button('Preview history').click())
    assert.equal(history.classes.length,standard?2:4)
    const routes={}
    for(const [index,row] of history.classes.entries()){
      assert.deepEqual(Object.keys(row.outputs).sort(),fields)
      const name=key.toLowerCase()+(index+1)
      routes[name]=row.outputs
      await label('Route ID '+(index+1)).fill(name)
    }
    const created=await invoke(path,'GET',()=>button('Create project').click())
    assert.deepEqual(created.profile.rules,[])
    assert.deepEqual(created.profile.routes,routes)
    assert.deepEqual(created.profile.class_fields,fields)
    const targets=[]
    for(const [index,value] of actions.entries()){
      const target=Object.keys(routes).find(id=>Object.values(routes[id]).flat().includes(value))
      assert(target)
      targets.push(target)
      await button('Add rule').click()
      await label('If field').nth(index).fill('labels')
      await label('Equals or includes').nth(index).fill(index?'payment':'vpn')
      await label('Then suggest').nth(index).selectOption(target)
    }
    const save=(status=200)=>invoke(path,'PUT',()=>button('Save profile').click(),status)
    const profile=await save()
    assert.deepEqual(profile.profile.rules.map(r=>r.route),targets)
    await tab('YAML')
    const [download]=await Promise.all([page.waitForEvent('download'),button('Export saved YAML').click()])
    const chunks=[]
    for await(const chunk of await download.createReadStream())chunks.push(chunk)
    const yaml=Buffer.concat(chunks).toString('utf8')
    assert.equal(yaml,profile.yaml)
    const editor=label('Profile draft')
    if(!standard){
      // A valid queue in another branch must be rejected under this parent.
      assert(yaml.includes('gateway'))
      await editor.fill(yaml.replace('gateway','settlement'))
      await save(400)
      await page.getByRole('alert').waitFor()
      await button('Reset').click()
      assert.equal(await editor.inputValue(),yaml)
    }
    await page.locator('input[type=file]').setInputFiles({
      name:key+'.yaml',mimeType:'application/yaml',buffer:Buffer.from(yaml+'\n# round trip\n')
    })
    const imported=await save()
    assert.deepEqual(imported.profile,profile.profile)
    assert.equal(imported.revision,profile.revision+1)
    saved.set(key,imported)
    await tab('Check issue')
    async function check(number){
      await label('Issue key').fill(key+'-'+number)
      return invoke(path+'/check','POST',()=>page.locator('form button[type=submit]').click())
    }
    assert.equal((await check(101)).route,targets[0])
    const conflict=await check(103)
    assert.equal(conflict.decision,'review')
    assert.equal(conflict.reason,'rule_conflict')
    await page.getByRole('heading',{name:'Human review',exact:true}).waitFor()
  }
  await tab('YAML')
  for(const [key,expected] of saved){
    const loaded=await invoke('projects/'+key,'GET',()=>page.locator('.picker select').selectOption(key))
    assert.deepEqual(loaded.profile,expected.profile)
    await page.waitForFunction(value=>document.querySelector('textarea')?.value===value,expected.yaml)
    assert.equal(await label('Profile draft').inputValue(),expected.yaml)
  }
  await tab('Automation')
  const mode=label('Index update mode')
  await mode.waitFor()
  assert.equal(await mode.inputValue(),'hybrid')
  for(const name of ['events','schedule','training','hybrid']){
    const changed=await invoke('projects/ATLAS/index','PUT',()=>mode.selectOption(name))
    assert.equal(changed.mode,name)
    await page.waitForFunction(value=>[...document.querySelectorAll('select')].some(s=>s.value===value&&!s.disabled),name)
    assert.equal(await mode.inputValue(),name)
    assert.equal(await button('Save schedule').count(),Number(['hybrid','schedule'].includes(name)))
    assert.equal(await button('Run now').isDisabled(),name==='training')
  }
  assert.deepEqual(errors,[])
  console.log('PORT and ATLAS setup, isolation, YAML, combination rejection human review and index modes OK')
} finally { await browser.close() }
