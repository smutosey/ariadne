import { chromium } from 'playwright-core'
import assert from 'node:assert/strict'
import { fileURLToPath } from 'node:url'

const browser=await chromium.launch({channel:process.env.BROWSER_CHANNEL || 'chrome',headless:true})
const page=await browser.newPage()
const errors=[]
page.on('pageerror', e=>errors.push(e.message))
page.setDefaultTimeout(4000)
const models=[{data_quality:{version:2,total:2,reviewed:0,flagged:2,quarantined:0,counts:{conflict:2},lexical_threshold:0.8,semantic_threshold:0.94,semantic:true},name:'Local TF-IDF',macro_f1:0.6,accuracy:0.5,recall_at_3:null}]
const profile={project:'STD',issue_type:'Request',features:['summary'],class_fields:['components'],new_classes:{mode:'threshold',minimum:3,excluded:[{components:['Software','Access']}]},routes:{network:{components:['Network']}},rules:[],write_enabled:false}
const project={profile,models,qwen:'ready',qwen_name:'Qwen',revision:1,model:null,trained:false,sample:'STD-101',yaml:'project: STD'}
const items=[{issue:'STD-101',decision:'review',route:null,reason:'rule_conflict',revision:1}]
const responses={
  desk:{revision:1,policy_revision:0,blocked:'manual_disabled',fields:{components:'Component'},items:[]},
  analyze:{snapshot:'sample',results:[{issue:'STD-1',peer:'STD-2',action:'same',object:'same',verdict:'same_intent',reason:'same_request'}]},
  labels:{qwen_available:true,policy:{lexical:0.8,semantic:0.94,auto_scan:false},semantic_available:true,snapshot:'sample',dataset_id:'fixture1',version:3,total:2,flagged:2,reviewed:0,quarantined:0,matched:2,limit:10,
    rows:[{issue:'STD-1',original:'network',route:'network',summary:'Sample',description:'',split:'train',action:null,reason:'conflict',score:1,peer:{issue:'STD-2',route:'other',summary:'Sample',description:''}},{issue:'STD-2',original:'other',route:'other',summary:'Sample',description:'',split:'validation',action:null,reason:'conflict',score:1,peer:null}],
    comparison:{model:'Char TF-IDF',n:10,before:0.6,after:0.7}},
  preview:{total:9,matched:9,classes:[
    {outputs:{components:['Network']},count:4},
    {outputs:{components:['Software','Access']},count:3},
    {outputs:{components:['Hardware','Mobile']},count:2}
  ]},
  connections:{items:[],targets:[],vault:false,write_urls:[]},catalog:[], simulator:{issues:[],events:[],metadata:{features:[],issue_types:['Incident'],fields:[],combinations:[]},webhook:false},
  processing:{enabled:false,items:[],counts:{pending:0,failed:0,completed:0,running:0,retrying:0},metrics:{confirmed:0,compared:0,matched:0,review:0}},
  routing:{revision:0,policy:{mode:'semi',enabled:false,fields:[],transitions:{},publish:false,fill_threshold:0.8,transition_threshold:0.95},fields:[],routes:[],recent:[],global_enabled:false,can_dispatch:false,shadow:false},
  analytics:{unavailable:true,health:{database:true,simulator:false,qwen:'disabled',resources:{cpu_cores:0.025,memory_bytes:113351066,memory_limit_bytes:null},jobs:{queued:0,running:0,failed:0}}},
  policy:{revision:0,mode:'all',threshold:0.8,repeated:true,high_confidence:true},
  STD:project, stats:{total:5,suggest:2,review:3,completed:5,new_classes:{mode:'threshold',minimum:3,excluded:[{components:['Software','Access']}]},routes:{network:2},feedback:{},failed_jobs:0}, inbox:{items}, feedback:{items:[]}, audit:{entries:[
    {at:'2026-01-02T03:04:05Z',action:'save',actor:'admin',category:'settings',details:{revision:1,changed_sections:['routes']}}
  ]},
  report:{project:'Demo',train:10,classes:2,models,selected:models[0].name,examples:[]},
  access:{users:[],tokens:[],scopes:['view','configure','train','models','check']},
  index:{cron:'0 3 * * *',timezone:'UTC',enabled:false,revision:1,next:[],runs:[]}
}
let loggedIn=false
await page.route('**/*',async route=>{
  const {pathname}=new URL(route.request().url())
  if(pathname.startsWith('/api/')){
    const name=pathname.split('/').pop()
    if(name==='session')return route.fulfill(loggedIn ? {json:{user:'admin',role:'admin',projects:['STD']}} : {status:401,json:{error:'Sign in'}})
    return route.fulfill({json:responses[name] || {}})
  }
  const file=pathname.startsWith('/assets/') ? pathname : '/index.html'
  return route.fulfill({path:fileURLToPath(new URL('../dist'+file,import.meta.url))})
})
// Compare rendered sRGB colors on opaque surfaces, independently of palette names.
async function contrast(selector,property='color',minimum=4.5){
  const pair=await page.locator(selector).first().evaluate((el,property)=>{
    let surface=el
    while(surface && getComputedStyle(surface).backgroundColor==='rgba(0, 0, 0, 0)'){
      surface=surface.parentElement
    }
    return [getComputedStyle(el)[property],getComputedStyle(surface).backgroundColor]
  },property)
  const [light,dark]=pair.map(color=>{
    assert(color.startsWith('rgb('),selector+' expected an opaque color: '+color)
    const [r,g,b]=color.match(/[0-9]+/g).map(channel=>{
      const c=Number(channel)/255
      return c<=0.04045?c/12.92:((c+0.055)/1.055)**2.4
    })
    return 0.2126*r+0.7152*g+0.0722*b
  }).sort((a,b)=>b-a)
  const ratio=(light+0.05)/(dark+0.05)
  assert(ratio>=minimum,selector+' '+property+' contrast '+ratio.toFixed(2)+' for '+pair.join(' on '))
}
async function verifyLayout(){
  await page.evaluate(()=>document.fonts.ready)
  const over=await page.evaluate(()=>document.documentElement.scrollWidth-window.innerWidth)
  if(over>0)assert.fail('Viewport overflow '+over+'px on '+await page.locator('h1').innerText())
}
async function expectTheme(resolved){
  await page.locator('html[data-theme="'+resolved+'"]').waitFor({state:'attached'})
}

async function verifyThemePicker(){
  loggedIn=true
  await page.emulateMedia({colorScheme:'light'})
  await page.goto('http://127.0.0.1/workspace')
  const picker=page.locator('select[data-theme-picker]')
  const root=page.locator('html')
  async function check(choice,resolved){
    await picker.waitFor()
    await expectTheme(resolved)
    assert.equal(await picker.inputValue(),choice)
    await contrast('select[data-theme-picker]')
    return root.evaluate(el=>getComputedStyle(el).backgroundColor)
  }
  const light=await check('system','light')
  assert.deepEqual(await picker.locator('option').evaluateAll(options=>options.map(o=>o.value).sort()),['dark','light','system'])
  await page.emulateMedia({colorScheme:'dark'})
  const dark=await check('system','dark')
  assert.notEqual(dark,light,'The page background must change with the system theme')

  for(const [choice,opposite,surface] of [['light','dark',light],['dark','light',dark]]){
    await picker.selectOption(choice)
    assert.equal(await check(choice,choice),surface)
    await page.emulateMedia({colorScheme:choice})
    await page.emulateMedia({colorScheme:opposite})
    assert.equal(await check(choice,choice),surface)
    await page.reload()
    assert.equal(await check(choice,choice),surface)
  }

  await picker.selectOption('system')
  assert.equal(await check('system','light'),light)
  await page.reload()
  assert.equal(await check('system','light'),light)
  await page.emulateMedia({colorScheme:'dark'})
  assert.equal(await check('system','dark'),dark)
}

async function exerciseTheme(colorScheme){
  await page.emulateMedia({colorScheme})
  for(const width of [320,390,768,1440]){
    await page.setViewportSize({width,height:844})
    for(const code of ['EN','RU']){
      loggedIn=false
      await page.goto('http://127.0.0.1/workspace')
      const button=page.getByRole('button',{name:code,exact:true})
      await button.click()
      await expectTheme(colorScheme)
      await verifyLayout()
      await contrast('.signin button[type=submit]')
      await contrast('#local-password','borderTopColor',3)
      const password=page.locator('#local-password')
      await page.locator('.password-control button').click()
      assert.equal(await password.getAttribute('type'),'text')
      await page.locator('.password-control button').click()
      assert.equal(await password.getAttribute('type'),'password')
      loggedIn=true
      await page.reload()
      await page.locator('.inbox .entry').first().waitFor()
      assert.equal(await page.locator('html').getAttribute('lang'),code.toLowerCase())
      assert.equal(await page.locator('h1').innerText(),code==='EN'?'Issue preview':'Предпросмотр заявки')
      await expectTheme(colorScheme)
      await contrast('select[data-theme-picker]')
      await contrast('.picker select','borderTopColor',3)
      await contrast('.tabs button[aria-pressed=true]')
      await contrast('.tabs button[aria-pressed=true] svg','color',3)
      await contrast('.issue-form button[type=submit]')
      await contrast('.issue-form input','borderTopColor',3)
      await page.locator('.route-guide summary').click()
      await page.locator('.route-line').first().waitFor()
      await page.keyboard.press('Control+k')
      const find=page.locator('.switch-input input')
      await find.fill('no-such-section')
      await page.locator('.switcher [role=status]').waitFor()
      await find.fill('')
      await find.press('ArrowDown')
      assert.equal(await find.getAttribute('aria-activedescendant'),'section-1')
      await find.press('Escape')
      await page.locator('.nav-trigger').click()
      await find.press('ArrowUp')
      await find.fill('a')
      await find.fill('')
      assert.equal(await page.locator('.matches').evaluate(el=>el.scrollTop),0)
      await find.fill('YAML')
      assert.equal(await page.locator('.matches').evaluate(el=>el.scrollTop),0)
      await find.press('Enter')
      await page.locator('.tabs [aria-pressed=true]').filter({hasText:'YAML'}).waitFor()
      await page.locator('.tabs button').first().click()
      const refresh=await page.locator('.filters button').evaluate(el=>{
        const text=[...el.childNodes].find(n=>n.nodeType===Node.TEXT_NODE && n.textContent.trim())
        const range=document.createRange()
        range.selectNodeContents(text)
        return {height:el.clientHeight,lines:range.getClientRects().length,overflow:el.scrollWidth>el.clientWidth}
      })
      assert.equal(refresh.lines,1,'Refresh wrapped')
      assert(!refresh.overflow,'Refresh clipped')
      if(width<=720)assert(refresh.height>=44,'Refresh touch target too small')
      for (const tab of await page.locator('.tabs button').all()){
        await tab.click()
        const intro=page.locator('.page-intro')
        await intro.waitFor()
        assert.equal(await intro.evaluate(el=>getComputedStyle(el).backgroundColor),'rgba(0, 0, 0, 0)')
        await contrast('.page-intro h1')
        await contrast('.page-intro p')
        const guide=intro.locator('button[aria-expanded]')
        if(await guide.count()){
          assert.equal(await guide.innerText(),code==='EN'?'How to use this page':'Как работать с разделом')
          await guide.click()
          assert.equal(await intro.locator('ol li').count(),3)
          const guideLayout=await intro.locator('ol li').evaluateAll(items=>items.map(item=>{
            const style=getComputedStyle(item)
            const number=item.querySelector('.step-number').getBoundingClientRect()
            const range=document.createRange()
            range.selectNodeContents(item.lastChild)
            const lines=Array.from(range.getClientRects())
            return style.display!=='list-item' && style.listStyleType==='none' &&
              style.borderTopWidth==='0px' && item.scrollWidth<=item.clientWidth+1 &&
              lines.length>0 && lines.every(line=>line.left>=number.right+7)
          }))
          assert(guideLayout.every(Boolean),'Guide numbers overlap text or have extra markers')
          await verifyLayout()
          await guide.click()
          assert.equal(await intro.locator('ol').count(),0)
        }
        if(await page.locator('#model-qwen:enabled').count()){
          await page.locator('#model-hybrid').check()
          await page.locator('#hybrid-threshold').fill('0.5')
          assert(await page.locator('#model-train button[type=submit]').isEnabled())
          await verifyLayout()
          await page.locator('#model-qwen').check()
          await page.locator('.qwen-options summary').click()
        }
        const retrieve=page.getByRole('switch',{name:code==='EN'?'Retrieve similar examples for Qwen':'Подбирать похожие примеры для Qwen'})
        if(await retrieve.count()){
          await verifyLayout()
          await retrieve.check()
          const k=page.getByRole('combobox',{name:code==='EN'?'Similar examples per request':'Похожих примеров на заявку'})
          assert.equal(await k.inputValue(),'5')
          await k.selectOption({label:'8'})
          await verifyLayout()
          await retrieve.uncheck()
        }
        if(await page.locator('section.labels').count()){
          await page.locator('.labels details summary').click()
          const aligned=await page.locator('.labels form input[type=checkbox]:visible').evaluateAll(boxes=>
            boxes.length>0 && boxes.every(box=>{
              const label=box.closest('label')
              const range=document.createRange()
              range.selectNodeContents(label.lastChild)
              return range.getBoundingClientRect().left>=box.getBoundingClientRect().right+5
            }))
          assert(aligned,'Label review checkbox detached from its caption')
          await page.locator('.labels article .judge button').click()
          await page.getByText(code==='EN'?'Same intent':'Цель заявок совпадает',{exact:true}).waitFor()
          await page.locator('.labels .queue').getByText(code==='EN'?/Possible label conflict/:/Возможный конфликт разметки/).waitFor()
          if(width===1440){
            const analyzePage=page.locator('.labels > .judge button')
            responses.analyze.snapshot='stale'
            await analyzePage.click()
            await page.locator('.labels [role=alert]').waitFor()
            assert.equal(await page.locator('.queue span').filter({hasText:'Qwen'}).count(),0)
            responses.analyze.snapshot=responses.labels.snapshot
            await analyzePage.click()
            await page.locator('.labels article .judge [role=status]').waitFor()
          }
          await page.locator('.queue input').first().check()
          await page.locator('.batch select').first().selectOption('correct')
          assert(await page.locator('.queue input').nth(1).isDisabled())
          await verifyLayout()
        }
        const preview=page.getByRole('button',{name:code==='EN'?'Preview history':'Просмотреть выборку',exact:true})
        if(await preview.count()){
          await preview.click()
          await page.getByText('Hardware, Mobile',{exact:false}).waitFor()
          assert.equal(await page.locator('.combination').count(),2)
        }
        if((await tab.innerText()).trim()===(code==='EN'?'Audit':'Журнал')){
          const columns=page.locator('.audit-columns')
          await columns.waitFor({state:'attached'})
          if(width<=768)assert(await columns.isHidden(),'Redundant audit header on narrow screens')
          else {
            const aligned=await columns.evaluate(el=>{
              const row=el.parentElement.querySelector('summary')
              return [...el.children].every((label,i)=>Math.abs(
                label.getBoundingClientRect().x-row.children[i].getBoundingClientRect().x
              )<1)
            })
            assert(aligned,'Audit heading and event columns must align')
          }
        }
        const steps=await page.locator('main .step-number:visible').evaluateAll(nodes=>nodes.every(el=>{
          const {width,height}=el.getBoundingClientRect()
          return Math.abs(width-height)<1 && width>=24 && width<=32
        }))
        assert(steps,'Distorted step marker on '+await tab.innerText())
        const apply=page.locator('.routing .apply')
        if(await apply.count()){
          const gap=await apply.evaluate(el=>el.querySelector('button').getBoundingClientRect().top-
            el.querySelector('h2').getBoundingClientRect().bottom)
          assert(gap>=12,'Routing save action touches heading')
        }
        await verifyLayout()
      }
      if(width===1440)await page.evaluate(()=>window.scrollTo(0,document.documentElement.scrollHeight))
      await page.locator('.tabs button').filter({hasText:'YAML'}).click()
      await page.locator('textarea.yaml').waitFor()
      assert(await page.evaluate(()=>window.scrollY===0),'New page opened below its heading')
      const draft=page.locator('textarea.yaml')
      await draft.fill('project: STD\n# local test')
      await page.getByRole('button',{name:code==='RU'?'EN':'RU',exact:true}).click()
      assert.equal(await draft.inputValue(),'project: STD\n# local test')
      await draft.fill(project.yaml)
      await button.click()
      await page.goto('http://127.0.0.1/')
      await page.locator('.metrics').waitFor()
      await expectTheme(colorScheme)
      await contrast('.lab-header .brand')
      await contrast('.lab-header .context')
      await verifyLayout()
      console.log(width,code,colorScheme,'OK')
    }
  }
}

try{
  await verifyThemePicker()
  for(const colorScheme of ['light','dark'])await exerciseTheme(colorScheme)
  assert.deepEqual(errors,[])
} finally { await browser.close() }
