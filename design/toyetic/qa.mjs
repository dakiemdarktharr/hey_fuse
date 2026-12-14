/** Independent headless Edge QA. No server, dependencies, or user browser profile.
 * node design/toyetic/qa.mjs [--screens-only]
 */
import {spawn} from 'node:child_process';
import {mkdir,writeFile} from 'node:fs/promises';
import {resolve,dirname} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
const here=dirname(fileURLToPath(import.meta.url)),root=resolve(here,'../..');
const out=resolve(here,'qa');await mkdir(out,{recursive:true});
const child=spawn(process.env.FUSE_BROWSER||'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',[
 '--headless=new','--disable-gpu','--no-first-run','--no-default-browser-check','--disable-background-networking',
 '--remote-debugging-port=0','--user-data-dir='+resolve(root,'.tools/tmp/toyetic-qa-'+Date.now()),'about:blank'
],{windowsHide:true,stdio:['ignore','ignore','pipe']});
const endpoint=await new Promise((yes,no)=>{let stderr='';const tm=setTimeout(()=>no(Error('Edge startup timeout')),20000);child.on('error',no);child.stderr.on('data',s=>{stderr+=s;const m=stderr.match(/DevTools listening on (ws:\/\/[^\s]+)/);if(m){clearTimeout(tm);yes(m[1]);}});});
const ws=new WebSocket(endpoint);await new Promise((yes,no)=>{ws.addEventListener('open',yes,{once:true});ws.addEventListener('error',no,{once:true});});
let id=0;const requests=new Map(),errors=[],checks=[];
ws.addEventListener('message',e=>{const m=JSON.parse(e.data);if(m.id){const r=requests.get(m.id);if(r){clearTimeout(r.tm);requests.delete(m.id);m.error?r.no(Error(m.error.message)):r.yes(m.result);}}else if(m.method==='Runtime.exceptionThrown')errors.push(m.params.exceptionDetails.exception?.description||m.params.exceptionDetails.text);});
function cdp(method,params={},sessionId){return new Promise((yes,no)=>{const n=++id,tm=setTimeout(()=>{requests.delete(n);no(Error('Timeout '+method));},20000);requests.set(n,{yes,no,tm});ws.send(JSON.stringify({id:n,method,params,...(sessionId?{sessionId}:{})}));});}
const {targetId}=await cdp('Target.createTarget',{url:'about:blank'});const {sessionId}=await cdp('Target.attachToTarget',{targetId,flatten:true});const send=(m,p)=>cdp(m,p,sessionId);
await send('Page.enable');await send('Runtime.enable');
async function js(expression){const r=await send('Runtime.evaluate',{expression,awaitPromise:true,returnByValue:true});if(r.exceptionDetails)throw Error(r.exceptionDetails.exception?.description||r.exceptionDetails.text);return r.result.value;}
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
async function assert(label,expression){const result=!!(await js(expression));checks.push({label,pass:result});if(!result)throw Error(label);}
async function click(action){await js(`document.querySelector('[data-action="${action}"]').click()`);}
async function shot(name){await sleep(350);const {data}=await send('Page.captureScreenshot',{format:'png'});await writeFile(resolve(out,name+'.png'),Buffer.from(data,'base64'));}
async function key(key,code=key,modifiers=0){await send('Input.dispatchKeyEvent',{type:'keyDown',key,code,modifiers});await send('Input.dispatchKeyEvent',{type:'keyUp',key,code,modifiers});}
async function loop(large,closed=true){await js('FuseToyetic.reset()');await click('arm');const r=await js("(()=>{let r=document.querySelector('#desktop').getBoundingClientRect();return {x:r.x,y:r.y,w:r.width,h:r.height}})()");const cx=r.x+r.w*.48,cy=r.y+r.h*.46,rx=r.w*(large?.45:.18),ry=r.h*(large?.42:.2);await send('Input.dispatchMouseEvent',{type:'mousePressed',x:cx+rx,y:cy,button:'left',clickCount:1});const n=closed?40:25;for(let i=1;i<=n;i++){const a=i/40*Math.PI*2;await send('Input.dispatchMouseEvent',{type:'mouseMoved',x:cx+rx*Math.cos(a),y:cy+ry*Math.sin(a),button:'left',buttons:1});}const a=n/40*Math.PI*2;await send('Input.dispatchMouseEvent',{type:'mouseReleased',x:cx+rx*Math.cos(a),y:cy+ry*Math.sin(a),button:'left',clickCount:1});}
try{
 await send('Emulation.setDeviceMetricsOverride',{width:1440,height:1000,deviceScaleFactor:1,mobile:false});
 await send('Emulation.setEmulatedMedia',{features:[{name:'prefers-reduced-motion',value:'no-preference'}]});
 await send('Page.navigate',{url:pathToFileURL(resolve(here,'index.html')).href});
 for(let i=0;i<50;i++){if(await js("document.readyState==='complete'&&!!window.FuseToyetic"))break;await sleep(100);}
 await assert('self-contained HTML loads',"!!window.FuseToyetic&&document.querySelectorAll('script[src],link[href]').length===0");
 await assert('initial compact menu',"FuseToyetic.getState().mode==='menu'&&document.querySelector('.cut-menu').offsetWidth<=240");
 await shot('01-menu');
 if(!process.argv.includes('--screens-only')){
  await key('Escape');await assert('collapse removes popup',"!document.querySelector('#assistant-popup').children.length");
  await js("document.querySelector('#buddy').click()");await click('ask');
  await js("document.querySelector('#ask-input').value='Nên sửa gì trước?';document.querySelector('.ask-form').requestSubmit()");await sleep(1050);
  await assert('question gets a sample reply',"FuseToyetic.getState().mode==='reply'");
  await click('review');await sleep(1050);await assert('problems are marked on the page',"document.querySelector('.artboard').classList.contains('marked')&&document.querySelectorAll('.review-note').length===2");
  await click('fix');await sleep(1700);
  await assert('one click fixes both problems, layout untouched',"FuseToyetic.getState().fixed.join()==='true,true,false'&&FuseToyetic.getState().layout==='split'");
  await key('Escape');await assert('closing keeps the fixes',"FuseToyetic.getState().fixed[1]&&FuseToyetic.getState().mode==='rest'");
  await key('z','KeyZ',2);await assert('one undo reverts the whole batch',"FuseToyetic.getState().fixed.every(x=>!x)");
  await js("document.querySelector('[data-booktab=layout]').click()");await assert('layout in use cannot be applied again',"document.querySelector('[data-action=use-layout]').disabled");
  await js("document.querySelector('[data-layout=center]').click()");await click('use-layout');await sleep(1000);
  await assert('layout applies on its own',"FuseToyetic.getState().layout==='center'&&!FuseToyetic.getState().fixed[0]");await click('undo');await assert('layout undo',"FuseToyetic.getState().layout==='split'");
  await js("document.querySelector('[data-booktab=review]').click()");await click('fix');await sleep(820);await key('Escape');await sleep(1200);
  await assert('Escape stops after first change',"FuseToyetic.getState().mode==='stopped'&&FuseToyetic.getState().fixed[0]&&!FuseToyetic.getState().fixed[1]");
  await click('undo');await assert('partial batch can be undone',"FuseToyetic.getState().fixed.every(x=>!x)");
  await click('board');await js("document.querySelector('[data-object=art]').focus()");await key('ArrowRight');
  await assert('board keyboard movement',"FuseToyetic.getState().positions.art[0]===2&&document.activeElement.dataset.object==='art'");await key('Delete');await assert('board delete',"FuseToyetic.getState().deleted.art");await click('board-undo');await assert('board undo restores object',"!FuseToyetic.getState().deleted.art");
  await js("document.querySelector('#note-input').value='Cho hình nhỏ lại';");await click('place-note');await assert('board note appears',"document.querySelector('.poster-note').textContent==='Cho hình nhỏ lại'");
  await loop(false,false);await assert('open loop cancelled',"FuseToyetic.getState().mode==='drawing'&&!document.querySelector('.lasso-ink').getAttribute('d')");
  await loop(false);await sleep(1050);await assert('closed loop opens review',"FuseToyetic.getState().mode==='review'");
  await loop(true);await assert('large loop opens board',"FuseToyetic.getState().mode==='board'");
  await js('FuseToyetic.reset()');await click('motion');
  for(const action of ['idle','hop','splat','stretch','spin','thinking','point','confused']){
   await js(`document.querySelector('[data-motion=${action}]').click();FuseToyetic.seek(50)`);
   await assert('motion '+action+' separate body and tail',"document.querySelector('#motion-actor').getAnimations({subtree:true}).length>=3");
   await assert('motion '+action+' scrub pauses',"document.querySelector('#motion-actor').getAnimations({subtree:true}).every(a=>a.playState==='paused')");
  }
  await assert('every key sits on the grid with a drawn cap',"(()=>{const k=[...document.querySelectorAll('.keyboard .key')],x=new Set(k.map(e=>e.offsetLeft));return k.length===10&&x.size===4&&k.every(e=>e.querySelector('.dish')&&(r=>{r.selectNodeContents(e.querySelector('span'));return r.getBoundingClientRect().width<=e.offsetWidth-18})(document.createRange()))})()");
  await assert('keys are level and the same size',"(()=>{const k=[...document.querySelectorAll('.keyboard .key')],one=k.slice(0,9),near=v=>Math.max(...v)-Math.min(...v)<=1;return k.every(e=>getComputedStyle(e).rotate==='none'&&!e.dataset.slip)&&near(one.map(e=>e.offsetWidth))&&near(one.map(e=>e.offsetHeight))&&new Set(k.map(e=>e.offsetTop)).size===3})()");
  const wheel=await js("(()=>{const r=document.querySelector('.wheel').getBoundingClientRect();return {x:r.x+40,y:r.y+r.height-18}})()");
  await js("document.querySelector('[data-motion=hop]').click();FuseToyetic.seek(0)");await sleep(60);
  await send('Input.dispatchMouseEvent',{type:'mousePressed',...wheel,button:'left',clickCount:1});await send('Input.dispatchMouseEvent',{type:'mouseMoved',x:wheel.x+60,y:wheel.y,button:'left',buttons:1});await send('Input.dispatchMouseEvent',{type:'mouseReleased',x:wheel.x+60,y:wheel.y,button:'left',clickCount:1});
  await assert('turning the wheel scrubs the motion',"document.querySelector('.wheel').ariaValueNow==='30'&&Math.abs(document.querySelector('#motion-actor').getAnimations({subtree:true})[0].currentTime-276)<2");
  await js("document.querySelector('.wheel').focus()");await key('ArrowRight');await assert('wheel arrow keys',"document.querySelector('.wheel').ariaValueNow==='32'");await key('End');await assert('wheel End key',"document.querySelector('.wheel').ariaValueNow==='100'");
  await js("document.querySelector('.pick-now').focus()");await key('ArrowDown');await sleep(350);
  await assert('dropdown opens inside the panel',"(()=>{const p=document.querySelector('.inspector').getBoundingClientRect();return document.querySelector('.pick-now').ariaExpanded==='true'&&[...document.querySelectorAll('.pick-option')].every(e=>{const r=e.getBoundingClientRect(),hit=document.elementFromPoint(r.x+r.width/2,r.y+r.height/2);return r.left>p.left&&r.right<p.right&&e.contains(hit)})})()");
  await shot('06-dropdown');await key('ArrowUp');await key('Enter');await assert('dropdown keyboard choice',"FuseToyetic.getState().rate===.5&&document.querySelector('.pick-list').hidden&&document.querySelector('.pick-now b').textContent==='0,5×'");
  await js("document.querySelector('.pick-now').click()");await key('Escape');await assert('Escape closes only the dropdown',"document.querySelector('.pick-list').hidden&&FuseToyetic.getState().inspector==='motion'");
  await js("document.querySelector('.pick-now').click();document.querySelector('[data-value=\"1\"]').click()");await assert('dropdown click choice',"FuseToyetic.getState().rate===1");
  await js("document.querySelector('[data-motion=hop]').click();FuseToyetic.seek(100)");
  await assert('hop returns to stable anchor',"(()=>{const m=new DOMMatrix(getComputedStyle(document.querySelector('#motion-actor')).transform);return Math.abs(m.e)<.01&&Math.abs(m.f)<.01&&Math.abs(m.a-1)<.01})()");
  await js("document.querySelector('#reduce-motion').checked=true;document.querySelector('#reduce-motion').dispatchEvent(new Event('change',{bubbles:true}))");
  await assert('reduced motion removes running animations',"!document.querySelector('#motion-actor').getAnimations({subtree:true}).length&&!document.querySelector('.buddy-art').getAnimations({subtree:true}).length");
  await js("document.querySelector('#reduce-motion').checked=false;document.querySelector('#reduce-motion').dispatchEvent(new Event('change',{bubbles:true}))");
  await click('palette');await js("document.querySelector('#color-paper').value='#f8f5ed';document.querySelector('#color-paper').dispatchEvent(new Event('input',{bubbles:true}))");
  await assert('palette edits live',"FuseToyetic.getState().colors.paper==='#F8F5ED'&&getComputedStyle(document.documentElement).getPropertyValue('--paper').trim()==='#F8F5ED'");
  await click('save-palette');await assert('palette saved locally',"JSON.parse(localStorage.getItem('fuse-toyetic-v1')).colors.paper==='#F8F5ED'");await click('reset-palette');
  await click('close-inspector');
  const br=await js("(()=>{let r=document.querySelector('#buddy').getBoundingClientRect();return {x:r.x+r.width/2,y:r.y+r.height/2}})()");
  await send('Input.dispatchMouseEvent',{type:'mousePressed',x:br.x,y:br.y,button:'left',clickCount:1});
  await send('Input.dispatchMouseEvent',{type:'mouseMoved',x:80,y:160,button:'left',buttons:1});await send('Input.dispatchMouseEvent',{type:'mouseReleased',x:80,y:160,button:'left',clickCount:1});
  await assert('buddy drag moves anchor',"parseFloat(document.querySelector('#assistant').style.left)<150");
  await sleep(400);await assert('dragging keeps the open menu',"FuseToyetic.getState().mode==='menu'");
  await assert('menu stays in viewport near top left',"(()=>{let a=document.querySelector('.cut-menu').getBoundingClientRect(),s=document.querySelector('#desktop').getBoundingClientRect();return a.left>=s.left&&a.top>=s.top&&a.right<=s.right&&a.bottom<=s.bottom})()");
  const clear="(()=>{const a=document.querySelector('#assistant-popup').getBoundingClientRect(),b=document.querySelector('#buddy').getBoundingClientRect(),s=document.querySelector('#desktop').getBoundingClientRect();return (a.right<=b.left||a.left>=b.right||a.bottom<=b.top||a.top>=b.bottom)&&a.left>=s.left&&a.right<=s.right&&a.top>=s.top&&a.bottom<=s.bottom})()";
  for(const [name,x,y] of [['top left',10,44],['top right',1354,44],['middle left',10,370],['middle right',1354,370],['bottom left',10,740],['bottom right',1354,740]]){
   for(const panel of ['menu','board']){
    await js(`(()=>{const h=document.querySelector('#assistant');h.style.right=h.style.bottom='auto';h.style.left='${x}px';h.style.top='${y}px';FuseToyetic.reset()})()`);
    if(panel==='board')await click('board');await sleep(60);await assert(name+' '+panel+' never covers Tia',clear);
   }
  }
  await js("document.querySelector('#assistant').style.cssText='';FuseToyetic.reset()");await js('document.activeElement.blur()');
  await key('2','Digit2');await sleep(1050);await assert('menu number key opens the review',"FuseToyetic.getState().mode==='review'");await js("document.querySelector('[data-booktab=layout]').click()");
  await sleep(450);
  await assert('close button shares the corner centre',"(()=>{const p=document.querySelector('.notebook'),a=p.getBoundingClientRect(),b=p.querySelector('.mini-close').getBoundingClientRect(),r=parseFloat(getComputedStyle(p).getPropertyValue('--r'));return Math.abs(a.right-r-(b.left+b.right)/2)<.6&&Math.abs(a.top+r-(b.top+b.bottom)/2)<.6})()");
  await js("document.querySelector('[data-layout=split]').click()");
  await assert('nothing in the notebook is cut off',"(()=>{const p=document.querySelector('.notebook').getBoundingClientRect();return [...document.querySelectorAll('.book-content *')].every(e=>{const r=e.getBoundingClientRect();return r.left>=p.left&&r.right<=p.right&&r.bottom<=p.bottom})})()");
  await js("document.querySelector('[data-booktab=review]').click()");
  await js('FuseToyetic.reset()');await click('board');await js("(()=>{const n=document.querySelector('#note-input');n.value='nháp';n.dispatchEvent(new Event('input',{bubbles:true}));document.querySelector('[data-object=art]').focus()})()");await key('ArrowRight');await js("0");
  await assert('unsaved note survives moving an object',"document.querySelector('#note-input').value==='nháp'");
  await js('FuseToyetic.reset()');for(const type of ['mousePressed','mouseReleased'])await send('Input.dispatchMouseEvent',{type,x:1050,y:300,button:'left',clickCount:1});
  await assert('clicking outside closes the menu',"FuseToyetic.getState().mode==='rest'");
  await js("document.querySelector('#assistant').style.cssText='';FuseToyetic.reset()");
  const slips=[],shapes=new Set();
  for(const open of ['menu','ask','review','layout','color','fix','board','error']){
   await js('FuseToyetic.reset()');
   if(['review','layout','color','fix'].includes(open)){await click('review');await sleep(1000);if(open==='fix')await click('fix');else await js(`document.querySelector('[data-booktab=${open}]').click()`);}
   else if(open==='error'){await click('motion');await click('error');}
   else if(open!=='menu')await click(open);
   await sleep(450);
   slips.push(...await js("[...document.querySelectorAll('#assistant-popup [data-slip]')].map(e=>+e.dataset.slip.split(' ')[1])"));
   shapes.add(await js("document.querySelector('#assistant-popup>*').dataset.skin||'menu'"));
   await assert(open+' shapes are all drawn',"[...document.querySelectorAll('#assistant-popup [data-skin]')].every(e=>e.querySelector(':scope>.skin .face'))");
   await assert(open+' has no title and at most 2 actions',"!document.querySelector('#assistant-popup h1,#assistant-popup h2')&&document.querySelectorAll('#assistant-popup :is(.solid-button,.text-button)').length<=2");
   await assert(open+' text stays on its piece',"[...document.querySelectorAll('#assistant-popup button')].every(e=>e.scrollWidth<=e.clientWidth+12)");
   const before=await js("document.querySelector('#assistant-popup').innerHTML");await js("window.dispatchEvent(new Event('resize'))");
   await assert(open+' looks the same when drawn again',"document.querySelector('#assistant-popup').innerHTML==="+JSON.stringify(before));
  }
  const mean=slips.reduce((a,b)=>a+b,0)/slips.length;console.log(`${slips.length} slips, mean ${mean.toFixed(2)} %, max ${Math.max(...slips)} %`);
  await assert('slips average about 5 %',String(mean>4.5&&mean<5.5));await assert('no slip over 8 %',String(Math.max(...slips)<=8));
  await assert('every job has its own paper',String(shapes.size>=5));
  await js('FuseToyetic.reset()');
 }
 await click('review');await sleep(1000);await shot('02-notebook');
 await click('background');await shot('03-dark');await click('background');
 await click('palette');await shot('04-palette');
 await click('motion');await js("document.querySelector('[data-motion=hop]').click();FuseToyetic.seek(33)");await shot('05-motion');
 for(const pct of [0,16,33,50,73,100]){await js(`FuseToyetic.seek(${pct})`);await shot('motion-hop-'+pct);}
 await click('close-inspector');
 for(const size of [{width:1024,height:768},{width:390,height:844}]){
  await send('Emulation.setDeviceMetricsOverride',{...size,deviceScaleFactor:1,mobile:false});await js('FuseToyetic.reset()');await sleep(400);
  await assert(size.width+' no horizontal page overflow',"document.documentElement.scrollWidth<=innerWidth");
  await assert(size.width+' menu inside workspace',"(()=>{let a=document.querySelector('.cut-menu').getBoundingClientRect(),s=document.querySelector('#desktop').getBoundingClientRect();return a.left>=s.left-1&&a.top>=s.top-1&&a.right<=s.right+1&&a.bottom<=s.bottom+1})()");
  await shot('menu-'+size.width);
  await click('review');await sleep(1400);await assert(size.width+' notebook fits viewport',"(()=>{let a=document.querySelector('.notebook').getBoundingClientRect();return a.left>=0&&a.right<=innerWidth&&a.top>=document.querySelector('#desktop').getBoundingClientRect().top&&a.bottom<=innerHeight-30})()");await shot('notebook-'+size.width);
 }
 await send('Emulation.setEmulatedMedia',{features:[{name:'prefers-reduced-motion',value:'reduce'}]});await click('motion');
 for(let i=0;i<20;i++){if(await js('FuseToyetic.getState().reduced'))break;await sleep(25);}
 await assert('OS reduced motion honored',"FuseToyetic.getState().reduced&&!document.querySelector('#motion-actor').getAnimations({subtree:true}).length");
 await assert('zero browser exceptions',JSON.stringify(errors.length===0));
 console.log('PASS '+checks.length+' checks. Screenshots in design/toyetic/qa.');
}catch(e){console.error(e);process.exitCode=1;await shot('failure').catch(()=>{});}
finally{await writeFile(resolve(out,process.argv.includes('--screens-only')?'screen-results.json':'results.json'),JSON.stringify({checkedAt:new Date().toISOString(),checks,errors},null,2));await cdp('Browser.close').catch(()=>{});ws.close();}
