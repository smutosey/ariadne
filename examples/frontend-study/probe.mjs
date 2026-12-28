import { build } from 'vite'
import vue from '@vitejs/plugin-vue'
import { svelte } from '@sveltejs/vite-plugin-svelte'
import { readFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { gzipSync } from 'node:zlib'
import { once } from 'node:events'
import { JSDOM } from 'jsdom'
import assert from 'node:assert/strict'
import { setTimeout as wait } from 'node:timers/promises'

const routes = Object.keys(JSON.parse(readFileSync(process.argv[2] || '../northstar/routes.json', 'utf8')))
assert.equal(routes.length, 40)
function controls(any, ru) {
  const label = ru ? (any ? 'ИЛИ' : 'И') : (any ? 'OR' : 'AND')
  return '<button id="op" hx-get="/toggle/' + Number(!any) + Number(ru) + '" hx-target="#editor">' + label +
    '</button><button id="locale" hx-get="/toggle/' + Number(any) + Number(!ru) + '" hx-target="#editor">EN / RU</button>'
}
let requests = 0
const server = createServer((req,res) => {
  if (!/^\/toggle\/[01]{2}$/.test(req.url)) return res.writeHead(404).end()
  requests++
  res.writeHead(200, {'Content-Type':'text/html; charset=utf-8'}).end(controls(req.url.at(-2)==='1',req.url.at(-1)==='1'))
})
server.listen(0,'127.0.0.1')
await once(server,'listening')
async function test(name,js) {
  requests=0
  const body = '<select id="route">'+routes.map(id=>'<option>'+id+'</option>').join('')+
    '</select><div id="editor">'+(name==='htmx'?controls(false,false):'')+'</div>'
  const dom=new JSDOM(body,{runScripts:'outside-only',pretendToBeVisual:true,url:'http://127.0.0.1:'+server.address().port})
  const w=dom.window
  const get=id=>w.document.getElementById(id)
  // jsdom requires an explicit XPath result type for HTMX.
  // The fixture uses only simple ASCII IDs, which need no escaping.
  w.CSS={escape: id=>{assert.match(id,/^[a-z]+$/i);return id}}
  const evaluate=w.XPathExpression.prototype.evaluate
  w.XPathExpression.prototype.evaluate=function(node,type=0,res=null){return evaluate.call(this,node,type,res)}
  try {
    w.eval(js)
    async function check(value) {
      for(let i=0;i<100 && get('op')?.textContent!==value;i++) await wait(10)
      assert.equal(get('op')?.textContent,value)
      await wait(35)
    }
    await check('AND')
    get('route').value='W2'
    get('op').click()
    await check('OR')
    get('locale').click()
    await check('ИЛИ')
    assert.equal(get('route').value,'W2')
    assert.equal(requests,name==='htmx'?2:0)
    console.log(name,Buffer.byteLength(js),gzipSync(js,{level:9}).length,requests)
  } finally {w.close()}
}
try {
  console.log('variant rawJS gzipJS fragmentRequests')
  await test('htmx',readFileSync('node_modules/htmx.org/dist/htmx.min.js','utf8'))
  for (const [name,entry,plugins] of [['react','react.tsx',[]],['vue','vue.ts',[vue()]],['svelte','svelte.ts',svelte()]]) {
    const result=await build({configFile:false,plugins,logLevel:'error',build:{
      write:false,minify:'esbuild',target:'es2022',rollupOptions:{input:entry,output:{format:'iife'}}
    }})
    const chunks=result.output.filter(a=>a.type==='chunk')
    assert.equal(chunks.length,1)
    await test(name,chunks[0].code)
  }
} finally {server.close()}
