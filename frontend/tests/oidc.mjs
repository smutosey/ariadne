// Run against the local Keycloak fixture. Read test passwords only from stdin.
import {chromium} from 'playwright-core'
import {readFileSync} from 'node:fs'
import assert from 'node:assert/strict'

const passwords = new Map(readFileSync(0,'utf8').trim().split(/\r?\n/).map(line => line.split(/\s+/)))
const base = 'http://127.0.0.1:8787'
const browser = await chromium.launch({channel:'chrome',headless:true})
let stage = 'initialization'
const page = await browser.newPage()
try {
  page.setDefaultTimeout(12000)
  const headers = {'X-Ariadne':'1'}
  const get = path => page.request.get(base+'/api/'+path,{headers})
  const check = key => page.request.post(base+'/api/projects/'+key+'/check',{headers,data:{issue:key+'-101'}})
  const tab = name => page.locator('.tabs').getByRole('button',{name,exact:true})
  const options = {
    observer:{STD:'viewer'}, dispatcher:{STD:'operator',LAB:'viewer'},
    trainer:{LAB:'ml_engineer'}, lead:{STD:'project_admin'}, unassigned:{}
  }
  await page.goto(base+'/workspace')
  assert.equal((await page.request.post(base+'/api/oidc/start')).status(),403)
  await page.locator('[data-theme-picker]').selectOption('dark')
  for(const [name,roles] of Object.entries(options)){
    stage=name+' login'
    await page.getByRole('button',{name:'Continue with Keycloak'}).click()
    await page.waitForURL('http://localhost:8180/realms/ariadne/**')
    stage=name+' username'
    await page.locator('#username, #reset-login').first().waitFor()
    if(await page.locator('#reset-login').isVisible()) await page.locator('#reset-login').click()
    await page.locator('#username').fill(name)
    stage=name+' password'
    await page.locator('#password').fill(passwords.get(name))
    stage=name+' submit'
    await page.locator('#kc-login').click()
    stage=name+' callback'
    await page.waitForURL(base+'/workspace**')
    await page.locator('html[data-theme=dark]').waitFor({state:'attached'})
    const session=await get('session')
    if(name==='unassigned'){
      assert.equal(session.status(),401)
      await page.getByRole('alert').waitFor()
      console.log('Unassigned user rejected')
      continue
    }
    assert.equal(session.status(),200)
    const current=await session.json()
    assert.deepEqual(current.roles,roles)
    assert.equal(current.display,name)
    assert(current.user.startsWith('oidc:'))
    assert.equal((await get('access')).status(),403)
    assert.equal((await get('connections')).status(),403)
    await page.locator('.tabs').waitFor()
    for(const key of ['STD','LAB']){
      stage=name+' '+key
      const role=roles[key]
      assert.equal((await get('projects/'+key)).status(),role?200:403)
      assert.equal((await check(key)).status(),role==='operator'?200:403)
      if(!role) continue
      await page.locator('.picker select').selectOption(key)
      await page.locator('.identity').getByText(role.replaceAll('_',' '),{exact:true}).waitFor()
      await page.locator('.nav-trigger:enabled').waitFor()
      stage=name+' '+key+' keyboard search'
      await page.keyboard.press('Control+k')
      await page.locator('.switcher[open]').waitFor()
      assert.equal(await page.locator('.matches [role=option]').count(),await page.locator('.tabs button').count())
      await page.keyboard.press('Escape')
      assert.equal(await tab('Access').count(),0)
      assert.equal(await tab('Connections').count(),0)
      assert.equal(await tab('Check issue').count(),Number(role==='operator'))
      assert.equal(await tab('Duty desk').count(),Number(role==='operator'))
      assert.equal((await get('projects/'+key+'/desk')).status(),role==='operator'?200:403)
      if(role==='operator'){
        await page.locator('[data-testid=desk]').waitFor()
        await page.locator('[data-testid=desk-item]').first().waitFor()
      }
      assert.equal(await tab('Automation').count(),Number(role==='ml_engineer'))
      assert.equal(await tab('Profile').count(),Number(role==='project_admin'))
    }
    stage=name+' logout'
    await page.getByRole('button',{name:'Sign out'}).click()
    await page.getByRole('button',{name:'Continue with Keycloak'}).waitFor()
    assert.equal((await get('session')).status(),401)
    console.log(name,'project boundaries, tabs and logout OK')
  }
} catch(e) {
  console.error('OIDC check failed at',stage,e.name,e.actual && typeof e.actual==='number'?e.actual:'')
  console.log(new URL(page.url()).pathname,await page.locator('input,button,a').evaluateAll(nodes=>nodes.map(n=>n.id).filter(Boolean)))
  process.exitCode=1
} finally {
  await browser.close()
}
