'use strict';
(() => {
const $=(s,r=document)=>r.querySelector(s), $$=(s,r=document)=>[...r.querySelectorAll(s)];
const esc=s=>String(s).replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const defaults={paper:'#F4F0E6',iron:'#252421',orange:'#FF5C00'};
const storageKey='fuse-toyetic-v1';
let colors={...defaults},mode='menu',bookTab='review',choice='split',layout='split';
let fixed=[false,false,false],beforePlan=null,step=0,batch=[],workTimer=null,toastTimer=null,generation=0;
let reduced=matchMedia('(prefers-reduced-motion: reduce)').matches,paused=false,rate=1,motion='hop',inspector=null,frameId=0;
let objectPositions={title:[0,0],art:[0,0],footer:[0,0]},objectDeleted={title:false,art:false,footer:false},selectedObject='title',note='',noteDraft=null,history=[];
const stage=$('#desktop'),buddy=$('#buddy');
let points=null,buddyDrag=null,objectDrag=null,dragMoved=false;
let buddyAnimations=[],testAnimations=[],buddyFinish=null;
let storageOK=true;
try{const data=JSON.parse(localStorage.getItem(storageKey)||'null');if(data){for(const k of Object.keys(defaults))if(/^#[0-9a-f]{6}$/i.test(data.colors?.[k]))colors[k]=data.colors[k].toUpperCase();}}catch{storageOK=false;}
const poseFor={idle:'idle',hop:'happy',splat:'idle',stretch:'listening',spin:'happy',thinking:'thinking',point:'pointing',confused:'confused',talk:'talking'};
const motionNames={idle:'Nghỉ',hop:'Nhảy',splat:'Nén',stretch:'Vươn',spin:'Xoay',thinking:'Phân tích',point:'Chỉ vị trí',confused:'Báo lỗi'};
const durationFor={idle:2400,hop:920,splat:1100,stretch:900,spin:1100,thinking:1800,point:760,confused:1200,talk:900};
const skinFor={'solid-button':'cut','soft-button':'round',key:'key'};
const button=(action,text,cls='soft-button',more='')=>`<button type="button" class="${cls}" data-action="${action}" ${skinFor[cls.split(' ')[0]]?`data-skin="${skinFor[cls.split(' ')[0]]}"`:''} ${more}>${text}</button>`;
const icon=d=>`<svg viewBox="0 0 24 24" aria-hidden="true">${d}</svg>`;
const icons={
 ask:icon('<path d="M4 5h16v11H11l-5 4v-4H4z"/>'),
 review:icon('<circle cx="10.5" cy="10.5" r="6.5"/><path d="M15.5 15.5 21 21"/>'),
 arm:icon('<path d="M18 6.5A8 8 0 1 0 20 12" stroke-dasharray="3.2 3.6"/>'),
 send:icon('<path d="M12 20V4M5 11l7-7 7 7"/>')};
const menuKeys={1:'ask',2:'review'};
const edits=['Tăng tương phản chữ chân trang','Căn thẳng hai dòng chân trang','Đổi bố cục'];
const rings=()=>`<div class="rings" aria-hidden="true">${'<i></i>'.repeat(7)}</div>`;
const tia=(pose='idle')=>TIA_ART[pose]||TIA_ART.idle;
const status=text=>{$('#status').textContent='';requestAnimationFrame(()=>$('#status').textContent=text);};
function toast(text){clearTimeout(toastTimer);$('#toast').textContent=text;$('#toast').hidden=false;toastTimer=setTimeout(()=>$('#toast').hidden=true,3400);status(text);}
function cancelWork(){clearTimeout(workTimer);workTimer=null;generation++;}
function cancelRig(list){list.forEach(a=>a.cancel());}
const frames=(items)=>items.map(([offset,transform])=>({offset,transform}));
function animateRig(host,action,{loop=false,speed=1}={}){
 const pose=poseFor[action]||'idle';host.innerHTML=tia(pose);host.dataset.motionState=action;
 const head=$('.tia-head',host),tail=$('.tia-tail',host);
 const origins={thinking:[56,72],pointing:[62,71],confused:[38,85],happy:[50,74]};
 const origin=origins[pose]||[54,72];head.style.transformOrigin=origin.join('px ')+'px';
 if(reduced||matchMedia('(prefers-reduced-motion: reduce)').matches)return [];
 const duration=durationFor[action]||900;
 const normal='translateY(0px) rotate(0deg) scale(1,1)';
 let actor=[[0,normal],[1,normal]],body=[[0,'scale(1,1)'],[1,'scale(1,1)']],cord=[[0,'rotate(0deg)'],[1,'rotate(0deg)']];
 if(action==='idle'){body=[[0,'translateY(0px)'],[.5,'translateY(-1.6px)'],[1,'translateY(0px)']];cord=[[0,'rotate(0deg)'],[.58,'rotate(3deg)'],[1,'rotate(0deg)']];}
 if(action==='hop'){
  actor=[[0,normal],[.16,normal],[.33,'translateY(-22px) rotate(-6deg)'],[.5,'translateY(-38px) rotate(0deg)'],[.72,'translateY(0px) rotate(3deg)'],[.86,'translateY(-4px) rotate(-1deg)'],[1,normal]];
  body=[[0,'scale(1,1)'],[.16,'scale(1.22,.77)'],[.29,'scale(.84,1.18)'],[.5,'scale(1,1)'],[.73,'scale(1.28,.72)'],[.87,'scale(.95,1.06)'],[1,'scale(1,1)']];
  cord=[[0,'rotate(0deg)'],[.19,'rotate(9deg)'],[.39,'rotate(-18deg)'],[.63,'rotate(13deg)'],[.83,'rotate(-8deg)'],[1,'rotate(0deg)']];
 }
 if(action==='splat'){body=[[0,'scale(1,1)'],[.18,'scale(.9,1.1)'],[.42,'scale(1.48,.35)'],[.61,'scale(1.45,.38)'],[.8,'scale(.78,1.23)'],[.91,'scale(1.08,.92)'],[1,'scale(1,1)']];cord=[[0,'rotate(0deg)'],[.47,'rotate(-22deg) scaleX(1.08)'],[.65,'rotate(-16deg)'],[.87,'rotate(16deg)'],[1,'rotate(0deg)']];}
 if(action==='stretch'){body=[[0,'scale(1,1)'],[.2,'scale(1.12,.86)'],[.5,'scale(.72,1.28)'],[.7,'scale(.82,1.2)'],[.88,'scale(1.08,.91)'],[1,'scale(1,1)']];cord=[[0,'rotate(0deg)'],[.57,'rotate(-14deg)'],[.85,'rotate(8deg)'],[1,'rotate(0deg)']];}
 if(action==='spin'){actor=[[0,'rotate(0deg)'],[.15,'rotate(-18deg)'],[.55,'translateY(-15px) rotate(190deg)'],[.85,'rotate(372deg)'],[1,'rotate(360deg)']];body=[[0,'scale(1,1)'],[.2,'scale(.9,1.1)'],[.5,'scale(.87,1.13)'],[.83,'scale(1.15,.85)'],[1,'scale(1,1)']];cord=[[0,'rotate(0deg)'],[.22,'rotate(-15deg)'],[.6,'rotate(28deg)'],[.9,'rotate(-10deg)'],[1,'rotate(0deg)']];}
 if(action==='thinking'){body=[[0,'rotate(0deg)'],[.35,'rotate(-7deg) translateY(-2px)'],[.65,'rotate(-5deg) translateY(-2px)'],[1,'rotate(0deg)']];cord=[[0,'rotate(0deg)'],[.48,'rotate(8deg)'],[1,'rotate(0deg)']];}
 if(action==='point'){actor=[[0,normal],[.2,'translate(-2px,2px)'],[.55,'translate(7px,-6px)'],[.8,'translate(5px,-4px)'],[1,normal]];body=[[0,'scale(1,1)'],[.2,'scale(1.1,.9)'],[.55,'scale(.91,1.1)'],[1,'scale(1,1)']];cord=[[0,'rotate(0deg)'],[.35,'rotate(-7deg)'],[.7,'rotate(6deg)'],[1,'rotate(0deg)']];}
 if(action==='confused'){body=[[0,'rotate(0deg)'],[.25,'rotate(-9deg)'],[.52,'rotate(7deg)'],[.78,'rotate(-3deg)'],[1,'rotate(0deg)']];cord=[[0,'rotate(0deg)'],[.38,'rotate(6deg)'],[.64,'rotate(-7deg)'],[1,'rotate(0deg)']];}
 if(action==='talk'){body=[[0,'scale(1,1)'],[.2,'scale(1.03,.97)'],[.5,'scale(.98,1.02)'],[.8,'scale(1.03,.97)'],[1,'scale(1,1)']];cord=[[0,'rotate(0deg)'],[.5,'rotate(4deg)'],[1,'rotate(0deg)']];}
 const animations=[host.animate(frames(actor),{duration,iterations:loop?Infinity:1,easing:'linear',fill:'both'}),head.animate(frames(body),{duration,iterations:loop?Infinity:1,easing:'ease-in-out',fill:'both'}),tail.animate(frames(cord),{duration,iterations:loop?Infinity:1,easing:'ease-in-out',fill:'both'})];
 if(action==='thinking')animations.push($('path:last-child',tail).animate([{strokeDashoffset:'0'},{strokeDashoffset:'-9'}],{duration:900,iterations:loop?Infinity:2,easing:'linear'}));
 if(action==='talk'){const mouth=$('ellipse:last-child',head);if(mouth){mouth.style.transformOrigin='54px 61.5px';animations.push(mouth.animate([{transform:'scaleY(1)'},{transform:'scaleY(.4)'},{transform:'scaleY(1)'}],{duration:420,iterations:loop?Infinity:2}));}}
 animations.forEach(a=>a.updatePlaybackRate(speed));return animations;
}
function buddyMotion(action='idle',loop=false){clearTimeout(buddyFinish);cancelRig(buddyAnimations);buddyAnimations=animateRig($('.buddy-art'),action,{loop});if(!loop&&action!=='idle')buddyFinish=setTimeout(()=>{if(!buddyDrag)buddyMotion(mode==='thinking'||mode==='applying'?'thinking':'idle',true);},durationFor[action]+80);}
function moodForMode(){return mode==='thinking'||mode==='applying'?'thinking':mode==='done'?'hop':mode==='error'?'confused':mode==='reply'?'talk':'idle';}
function setMode(next,{animate=true}={}){
 if(mode==='applying'&&next!=='done')cancelWork();else if(mode==='thinking')cancelWork();
 mode=next;points=null;$('#desktop').classList.toggle('drawing',next==='drawing');$('.circle-hint').hidden=next!=='drawing';setTrail('');
 if(next!=='board')$('.artboard').classList.remove('board-mode');
 $('#buddy').setAttribute('aria-expanded',String(!['rest','drawing'].includes(next)));
 
 renderPopup();updateArtboard();
 if(animate){const action=moodForMode();buddyMotion(action,['idle','thinking','talk'].includes(action));}
}
// ---- Hand-made look. Same seed, same result, so nothing jumps when a panel is drawn again.
function hash(text){let h=2166136261;for(const c of String(text))h=Math.imul(h^c.charCodeAt(0),16777619);h^=h>>>15;h=Math.imul(h,2246822507);return (h^h>>>13)>>>0;}
function random(seed){let a=hash(seed);return ()=>{a=a+0x6D2B79F5|0;let t=Math.imul(a^a>>>15,1|a);t=t+Math.imul(t^t>>>7,61|t)^t;return ((t^t>>>14)>>>0)/4294967296;};}
// Closed outline through [x,y,radius] corners, each side bowed slightly as if cut by hand.
function cutPath(points,rnd){
 const n=points.length,at=(a,b,d)=>{const l=Math.hypot(b[0]-a[0],b[1]-a[1])||1,t=Math.min(d/l,.5);return [a[0]+(b[0]-a[0])*t,a[1]+(b[1]-a[1])*t];},f=p=>p.slice(0,2).map(v=>+v.toFixed(1)).join(' ');
 let d='';
 points.forEach((p,i)=>{
  const before=points[(i+n-1)%n],after=points[(i+1)%n],enter=at(p,before,p[2]),leave=at(p,after,p[2]),next=at(after,p,after[2]);
  const l=Math.hypot(next[0]-leave[0],next[1]-leave[1])||1,bow=(rnd()-.5)*Math.min(6.4,l*.06);
  const mid=[(leave[0]+next[0])/2-(next[1]-leave[1])/l*bow,(leave[1]+next[1])/2+(next[0]-leave[0])/l*bow];
  d+=(i?'':'M'+f(enter))+`Q${f(p)} ${f(leave)}Q${f(mid)} ${f(next)}`;
 });
 return d+'Z';
}
function outline(shape,w,h,rnd,tail){
 const off=m=>(rnd()-.5)*2*m,r=v=>v*(1+off(.08)),box=(radius,wander)=>[[off(wander),off(wander),r(radius)],[w+off(wander),off(wander),r(radius)],[w+off(wander),h+off(wander),r(radius)],[off(wander),h+off(wander),r(radius)]];
 if(shape==='cut'){const s=Math.min(w*.08,h*.16);return [[rnd()*s,h*.05*rnd(),2],[w-s*rnd(),-h*.04*rnd(),2],[w-s*rnd()*.4,h*(1-.07*rnd()),2],[s*(.4+rnd()*.6),h,2]];}
 if(shape==='round')return box(9,1.1);
 if(shape==='pill')return box(h/2,1);
 if(shape==='square')return box(3,1.4);
 if(shape==='card')return box(24,2.4);
 if(shape==='sheet')return box(3,3);
 if(shape==='slab')return [[4,0,20],[w,5,9],[w-5,h,22],[0,h-4,7]];
 if(shape==='tray'){const c=15;return [[c,1,3],[w-c,-1,3],[w+1,c,3],[w-1,h-c*1.05,3],[w-c*.95,h+1,3],[c,h-1,3],[1,h-c,3],[-1,c*1.06,3]];}
 if(shape==='ticket'){const teeth=13,p=[[0,1,5],[w,-1,5]];for(let i=0;i<=teeth*2;i++)p.push([w-w*i/(teeth*2)+(i%(teeth*2)?off(.6):0),h-(i%2?8+off(.6):0),.8]);return p;}
 if(shape==='scrap'||shape==='bubble'){
  const p=box(shape==='bubble'?h*.46:19,2.2);
  if(tail){
   const x=tail.left?w*.17:w*.83,lean=tail.left?-7:7;
   if(tail.side==='up')p.splice(3,0,[x+9,h,2],[x+lean,h+12,1],[x-9,h,2]);
   else p.splice(1,0,[x-9,0,2],[x+lean,-12,1],[x+9,0,2]);
  }
  return p;
 }
 throw new Error('Unknown shape: '+shape);
}
// A keycap seen from above: four sloping sides that run into each other, and a dished top where the label sits.
let capId=0;
function keycap(w,h,rnd){
 const off=m=>(rnd()-.5)*2*m,body=cutPath([[1+off(.8),1,8],[w-1+off(.8),1+off(.8),9],[w-1,h-1,10],[1,h-1+off(.8),9]],rnd);
 const l=9+off(1),t=4+off(.6),R=w-9+off(1),b=h-12+off(.8),id='cap'+capId++,side=(name,p)=>`<polygon class="${name}" points="${p}"/>`;
 return `<clipPath id="${id}"><path d="${body}"/></clipPath><g class="cap"><g clip-path="url(#${id})"><path class="front" d="${body}"/><g filter="url(#smudge-small)">${side('back',`0,0 ${w},0 ${R},${t+3} ${l},${t+3}`)}${side('left',`0,0 ${l+3},${t} ${l+3},${b} 0,${h}`)}${side('right',`${w},0 ${R-3},${t} ${R-3},${b} ${w},${h}`)}</g></g><path class="rim" d="${body}"/><path class="dish" d="${cutPath([[l,t,8],[R,t,8],[R-1,b,9],[l+1,b,9]],rnd)}"/></g>`;
}
const castOf={card:[4,6],scrap:[3,5],bubble:[3,4],sheet:[2,4],ticket:[4,5],tray:[4,6],slab:[5,6],cut:[2.5,3.5]};
function paint(root){
 const host=$('#assistant');
 $$('[data-skin]',root).forEach((el,i)=>{
  const shape=el.dataset.skin,w=el.offsetWidth,h=el.offsetHeight;if(!w||!h)return;
  const draw=html=>{let svg=$(':scope>.skin',el);if(!svg){svg=document.createElementNS('http://www.w3.org/2000/svg','svg');svg.setAttribute('class','skin');svg.setAttribute('aria-hidden','true');el.prepend(svg);}svg.innerHTML=html;};
  if(shape==='key'){draw(keycap(w,h,random('key'+i)));return;}
  const tail=['up','down'].includes(host.dataset.side)?{side:host.dataset.side,left:host.dataset.h==='left'}:null;
  const d=cutPath(outline(shape,w,h,random(shape+i+el.textContent.length),tail),random('bow'+shape+i)),[x,y]=castOf[shape]||[0,0];
  draw(`${x?`<path class="cast" d="${d}" transform="translate(${x} ${y})"/>`:''}<path class="face" d="${d}"/>`);
 });
}
// One slip per element: crooked, out of line, or a little off in size. 2 to 8 %, 5 % on average.
const handPlaced='.menu-item,.key,.panel p,.solid-button,.text-button,.book-tabs button,.review-note,.layout-card,.plan-steps li,.paint-box,.ask-form';
function humanize(root,key){
 const all=$$(handPlaced,root),pick=random(key),order=all.map((_,i)=>[pick(),i]).sort((a,b)=>a[0]-b[0]).map(x=>x[1]);
 order.forEach((n,rank)=>{
  const el=all[n],pct=.02+.06*(rank+.5)/all.length,sign=pick()<.5?-1:1,w=el.offsetWidth,h=el.offsetHeight;
  const wide=el.matches('p,.ask-form,.paint-box'),kind=el.matches('.menu-item,.key')?'tilt':wide?'shift':['tilt','shift','size'][Math.floor(pick()*3)];
  // Wide pieces are judged over 160 px, or a 5 % slip would look like a fall.
  if(kind==='tilt')el.style.rotate=(sign*Math.atan(pct*Math.min(w,160)/w)*180/Math.PI).toFixed(2)+'deg';
  if(kind==='shift')el.style.translate=`${((wide?1:sign)*pct*Math.min(w,110)).toFixed(1)}px ${(sign*pct*Math.min(h,40)).toFixed(1)}px`;
  if(kind==='size')el.style.scale=(1+sign*pct).toFixed(3);
  el.dataset.slip=kind+' '+(pct*100).toFixed(1);
 });
}
const shapeOf={notebook:'card',scrap:'scrap',sheet:'sheet',ticket:'ticket',tray:'tray',slab:'slab'};
// No titles: the content itself has to say what the panel is for. `name` is only for screen readers.
function panel(kind,name,content){return `<section class="panel ${kind}" data-panel="${kind}" data-skin="${shapeOf[kind]}" aria-label="${name}">${{notebook:rings(),sheet:'<i class="tape"></i>'}[kind]||''}${content}${button('rest','×','mini-close','aria-label="Đóng"')}</section>`;}
const bubble=(text,action,label,busy='')=>`<div class="panel bubble" data-panel="bubble" data-skin="bubble"><span>${text}</span>${busy}${button(action,label,'text-button')}</div>`;
const reviewTabs=()=>`<div class="book-tabs" role="tablist" aria-label="Loại gợi ý">${[['review','Lỗi'],['layout','Bố cục'],['color','Màu']].map(([k,label])=>`<button role="tab" data-booktab="${k}" id="booktab-${k}" ${bookTab===k?'data-skin="cut"':''} aria-selected="${bookTab===k}" tabindex="${bookTab===k?0:-1}" aria-controls="book-content">${label}</button>`).join('')}</div>`;
const posterColors=[['#EFEEE5',31],['#373D36',27],['#C7D27B',23],['#A6B66C',19]];
function renderPopup(){
 let html='';
 const broken=[0,1].filter(i=>!fixed[i]);
 if(mode==='menu')html=`<nav class="cut-menu" data-panel="menu" aria-label="Fuse">${[['ask','Đặt câu hỏi','1'],['review','Nhận xét thiết kế','2'],['arm','Khoanh vùng','C']].map(([a,label,key],i)=>`<button class="menu-item ${i===1?'featured':''}" data-action="${a}" data-skin="cut" style="--i:${i}" aria-keyshortcuts="${key}"><span class="menu-icon" aria-hidden="true">${icons[a]}</span><span class="menu-name">${label}</span></button>`).join('')}</nav>`;
 if(mode==='thinking')html=bubble('Đang phân tích','rest','Dừng','<span class="dots" aria-hidden="true"><i></i><i></i><i></i></span>');
 if(mode==='ask')html=panel('scrap','Đặt câu hỏi',`<form class="ask-form"><input id="ask-input" aria-label="Câu hỏi" placeholder="Hỏi hoặc yêu cầu chỉnh sửa" required maxlength="300"><button class="solid-button" data-skin="cut" type="submit" aria-label="Gửi">${icons.send}</button></form>`);
 if(mode==='reply')html=panel('sheet','Trả lời',`<p>Chữ chân trang quá nhạt và hai dòng bị lệch nhau. Nên sửa hai chỗ này trước khi đổi bố cục.</p>${button('review','Xem chỗ cần sửa','solid-button')}`);
 if(mode==='review'){
  let content='';
  if(bookTab==='review')content=broken.length?broken.map(i=>`<div class="review-note"><span class="review-number">${i+1}</span><span>${['Chữ chân trang quá nhạt. Tăng độ tương phản.','Hai dòng chân trang bị lệch. Căn cùng một hàng.'][i]}</span></div>`).join('')+button('fix',broken.length>1?`Sửa ${broken.length} lỗi`:'Sửa lỗi này','solid-button'):'<p>Không còn lỗi nào.</p>';
  if(bookTab==='layout')content=`<div class="layout-choices">${[['split','Hai cột'],['center','Canh giữa'],['type','Chữ lớn']].map(([k,n])=>`<button class="layout-card" data-layout="${k}" aria-pressed="${choice===k}"><span class="layout-thumb ${k}"><i></i><i></i></span>${n}</button>`).join('')}</div>${button('use-layout',choice===layout?'Đang dùng':'Áp dụng','solid-button',choice===layout?'disabled':'')}`;
  if(bookTab==='color')content=`<p>Bấm một màu để sao chép mã.</p><div class="paint-box"><div class="paint">${posterColors.map(([c,w])=>`<i style="width:${w}%;background:${c}"></i>`).join('')}</div><div class="hexes">${posterColors.map(([c,w])=>`<button data-copy="${c}" style="width:${w}%" aria-label="Sao chép mã ${c}">${c}</button>`).join('')}</div></div>`;
  html=panel('notebook','Nhận xét thiết kế',reviewTabs()+`<div class="book-content" id="book-content" role="tabpanel" aria-labelledby="booktab-${bookTab}">${content}</div>`);
 }
 if(mode==='applying')html=`<section class="panel ticket" data-panel="ticket" data-skin="ticket" aria-label="Đang sửa"><ol class="plan-steps">${batch.map((n,i)=>`<li class="${i<step?'done':i===step?'working':''}"><i>${i<step?'✓':i+1}</i>${edits[n]}</li>`).join('')}</ol>${button('stop','Dừng','text-button')}</section>`;
 if(mode==='done')html=bubble(batch[0]===2?'Đã đổi bố cục':`Đã sửa ${batch.length} lỗi`,'undo','Hoàn tác');
 if(mode==='stopped')html=bubble(`Đã dừng, xong ${step}/${batch.length}`,step?'undo':'rest',step?'Hoàn tác':'Đóng');
 if(mode==='board')html=panel('tray','Bản nháp',`<p>Kéo vật thể để di chuyển. Nhấn Delete để xóa.</p><textarea id="note-input" class="note-input" aria-label="Ghi chú" maxlength="160" placeholder="Ghi thay đổi bạn muốn">${esc(noteDraft??note)}</textarea><div class="button-row">${button('place-note','Thêm ghi chú','solid-button')}${history.length?button('board-undo','Hoàn tác','text-button'):''}</div>`);
 if(mode==='error')html=panel('slab','Lỗi kết nối',`<p>Claude chưa đăng nhập. Mở Terminal, chạy <code>claude</code> để đăng nhập, rồi bấm Thử lại.</p>${button('retry','Thử lại','solid-button')}`);
 $('.artboard').classList.toggle('marked',mode==='review'&&bookTab==='review'&&broken.length>0);
 const popup=$('#assistant-popup'),kind=/data-panel="(\w+)/.exec(html)?.[1]||'',active=document.activeElement,hadFocus=popup.contains(active),was=active?.dataset?.action;
 const same=!!kind&&popup.dataset.kind===kind;popup.classList.toggle('still',same);popup.dataset.kind=kind;popup.innerHTML=html;
 if(hadFocus)(same&&was&&$(`[data-action="${was}"]:not(:disabled)`,popup)||$('.solid-button',popup)||$('.menu-item',popup)||$('.text-button,.soft-button',popup)||$('#buddy')).focus({preventScroll:true});
 positionPopup();paint(popup);humanize(popup,kind+(kind==='notebook'?bookTab:''));
}
// Above Tia if it fits, then below, then beside, so a panel never covers her.
function positionPopup(){
 const popup=$('#assistant-popup'),host=$('#assistant'),W=stage.clientWidth,H=stage.clientHeight,gap=12,edge=12;
 const x=host.offsetLeft,y=host.offsetTop,w=host.offsetWidth,h=host.offsetHeight,onLeft=x+w/2<W/2;
 host.dataset.h=onLeft?'left':'right';if(!popup.firstElementChild)return;
 const pw=popup.offsetWidth,ph=popup.offsetHeight,fit=(v,max)=>Math.max(edge,Math.min(max-edge,v));
 let left=fit(onLeft?x:x+w-pw,W-pw),top,side='up';
 if(y-gap-ph>=edge)top=y-gap-ph;
 else if(y+h+gap+ph<=H-edge){top=y+h+gap;side='down';}
 else{side='beside';left=fit(onLeft?x+w+gap:x-gap-pw,W-pw);top=fit(y+h/2-ph/2,H-ph);}
 host.dataset.side=side;popup.style.left=left-x+'px';popup.style.top=top-y+'px';
 popup.style.setProperty('--origin',side==='beside'?(onLeft?'0 50%':'100% 50%'):`${onLeft?'8%':'92%'} ${side==='up'?'100%':'0'}`);
 
}
function snapshot(){return {fixed:[...fixed],layout,positions:structuredClone(objectPositions),deleted:{...objectDeleted},note};}
function restore(s){fixed=[...s.fixed];layout=s.layout;objectPositions=structuredClone(s.positions);objectDeleted={...s.deleted};note=s.note;updateArtboard();}
function updateArtboard(){const a=$('#artboard');a.dataset.layout=layout;fixed.forEach((v,i)=>a.classList.toggle('fixed-'+(i+1),v));a.classList.toggle('board-mode',mode==='board');$$('.board-object').forEach(el=>{const k=el.dataset.object;el.hidden=objectDeleted[k];el.style.translate=objectPositions[k].map(v=>v+'px').join(' ');el.tabIndex=mode==='board'?0:-1;el.classList.toggle('selected',mode==='board'&&k===selectedObject);});$('.poster-note').hidden=!note;$('.poster-note').textContent=note;}
function thinking(next='review'){cancelWork();setMode('thinking');const gen=generation;workTimer=setTimeout(()=>{if(gen!==generation)return;setMode(next);status('Đã phân tích xong.');},reduced?100:900);}
function apply(list){cancelWork();batch=list;beforePlan=snapshot();step=0;setMode('applying');const gen=generation;const tick=()=>{workTimer=setTimeout(()=>{if(gen!==generation)return;const n=batch[step];fixed[n]=true;if(n===2)layout=choice;step++;updateArtboard();if(step===batch.length){setMode('done');status('Đã sửa xong. Nhấn Ctrl+Z để hoàn tác.');}else{renderPopup();tick();}},reduced?160:730);};tick();}
function stop(){cancelWork();mode='stopped';renderPopup();buddyMotion('idle',true);status(`Đã dừng sau ${step} chỉnh sửa.`);}
function undo(){if(!beforePlan){toast('Không có gì để hoàn tác.');return;}cancelWork();restore(beforePlan);beforePlan=null;bookTab=batch[0]===2?'layout':'review';step=0;setMode('review');status('Đã hoàn tác.');}
function boardPush(){history.push(snapshot());if(history.length>25)history.shift();}
function undoBoard(){if(history.length){noteDraft=null;restore(history.pop());renderPopup();status('Đã hoàn tác.');}}
function setTrail(d){$$('.lasso-layer path').forEach(p=>p.setAttribute('d',d));}
function arm(){closeInspector();setMode('drawing');buddyMotion('stretch');status('Khoanh kín vùng cần hỗ trợ. Esc để hủy.');}
function displayPalette(){
 cancelAnimationFrame(frameId);inspector='palette';setMode('rest');const box=$('#inspector-body');$('#inspector').hidden=false;
 box.innerHTML=`${button('close-inspector','×','mini-close','aria-label="Đóng"')}${[['paper','Nền'],['iron','Chữ và viền'],['orange','Điểm nhấn']].map(([k,n])=>`<div class="color-row"><input type="color" id="color-${k}" data-color-key="${k}" value="${colors[k]}"><div><label for="color-${k}">${n}</label><code id="hex-${k}">${colors[k]}</code></div></div>`).join('')}<p id="contrast-readout" role="status"></p><div class="button-row">${button('save-palette','Lưu','solid-button')}${button('reset-palette','Về mặc định','text-button')}</div>`;
 contrastReadout();paint(box);
}
function luminance(hex){const a=hex.slice(1).match(/../g).map(v=>parseInt(v,16)/255).map(v=>v<=.04045?v/12.92:((v+.055)/1.055)**2.4);return .2126*a[0]+.7152*a[1]+.0722*a[2];}
function contrast(a,b){const x=luminance(a),y=luminance(b);return (Math.max(x,y)+.05)/(Math.min(x,y)+.05);}
function contrastReadout(){if(!$('#contrast-readout'))return;const paper=contrast(colors.iron,colors.paper),orange=contrast(colors.iron,colors.orange);$('#contrast-readout').textContent=Math.min(paper,orange)>=4.5?'':'Chữ khó đọc trên nền này. Chọn màu chữ đậm hơn hoặc nền sáng hơn.';}
function applyColors(){for(const[k,v]of Object.entries(colors))document.documentElement.style.setProperty('--'+k,v);contrastReadout();}
function displayMotion(){inspector='motion';setMode('rest');const box=$('#inspector-body');$('#inspector').hidden=false;box.innerHTML=`${button('close-inspector','×','mini-close','aria-label="Đóng"')}<div class="motion-sandbox"><div class="motion-actor" id="motion-actor"></div></div><div class="keyboard" role="group" aria-label="Chuyển động">${Object.entries(motionNames).map(([k,n])=>`<button class="key" data-skin="key" data-motion="${k}" aria-pressed="${motion===k}"><span>${n}</span></button>`).join('')}${button('motion-replay','<span>Phát lại</span>','key')}${button('motion-play','<span>Tạm dừng</span>','key space')}</div><div class="playback">${thumbwheel()}${dropdown('speed','Tốc độ',speeds,rate)}</div><label class="toggle"><input type="checkbox" id="reduce-motion" ${reduced?'checked':''}>Giảm chuyển động</label>${button('error','Xem thông báo lỗi','text-button')}`;paint(box);humanize(box,'motion');playTestMotion(motion);}
// Thumbwheel: a ribbed drum seen edge-on. Dragging turns it; the bars above show the value.
const ribs=44,bars=14;
const thumbwheel=()=>`<div class="wheel" id="scrubber" role="slider" tabindex="0" aria-label="Vị trí trong chuyển động" aria-valuemin="0" aria-valuemax="100" aria-valuenow="0"><svg viewBox="0 0 190 64" aria-hidden="true"><g class="bars">${Array.from({length:bars},(_,i)=>{const h=3+i*i*.085;return `<path d="M${14+i*11.8} ${21-h}l8 -${(h*.12).toFixed(1)}v${(h*1.12).toFixed(1)}h-8z"/>`;}).join('')}</g><path class="slot" d="M5 27Q3 26 8 25L183 26Q188 26 187 31L188 58Q188 62 183 62L8 61Q3 62 4 57Z"/><path class="drum" d="M15 32Q95 27 175 32V54Q95 61 15 54Z"/><path class="ribs"/><path class="gleam" d="M15 34Q95 29 175 34V38Q95 34 15 38Z"/></svg></div>`;
function turnWheel(percent){
 const wheel=$('#scrubber'),value=Math.round(percent);wheel.setAttribute('aria-valuenow',value);wheel.setAttribute('aria-valuetext',value+'%');
 $$('.bars path',wheel).forEach((bar,i)=>bar.classList.toggle('on',percent>0&&percent/100*bars>=i+.5));
 // The turn is a whole number of ribs, so a looping motion wraps without a jump.
 const pitch=Math.PI*2/ribs,shift=percent/100*12%1*pitch;let d='';
 for(let a=-Math.PI/2+shift;a<Math.PI/2;a+=pitch){const x=95+80*Math.sin(a),bulge=3*Math.cos(a);d+=`M${x.toFixed(1)} ${(32.5-bulge).toFixed(1)}V${(53.5+bulge).toFixed(1)}`;}
 $('.ribs',wheel).setAttribute('d',d);
}
let wheelDrag=null;
const wheelValue=()=>Number($('#scrubber').getAttribute('aria-valuenow')),seekWheel=value=>{const v=Math.max(0,Math.min(100,value));seekMotion(v);turnWheel(v);};
document.addEventListener('pointerdown',e=>{const wheel=e.target.closest('.wheel');if(!wheel||e.button!==0)return;wheelDrag={x:e.clientX,value:wheelValue()};wheel.setPointerCapture(e.pointerId);seekWheel(wheelDrag.value);});
document.addEventListener('pointermove',e=>{if(wheelDrag&&$('#scrubber'))seekWheel(wheelDrag.value+(e.clientX-wheelDrag.x)/2);});
for(const type of ['pointerup','pointercancel'])document.addEventListener(type,()=>wheelDrag=null);
document.addEventListener('wheel',e=>{if(!e.target.closest('.wheel'))return;e.preventDefault();seekWheel(wheelValue()-Math.sign(e.deltaY)*4);},{passive:false});
// Dropdown: the choices fan out like a stack of cut cards, the current one sticking out in orange.
const speeds=[[.25,'0,25×'],[.5,'0,5×'],[1,'1×'],[1.5,'1,5×']];
const dropdown=(id,label,options,value)=>`<div class="pick" id="${id}"><button type="button" class="pick-now" data-skin="cut" role="combobox" aria-haspopup="listbox" aria-expanded="false" aria-controls="${id}-list" aria-label="${label}"><small>${label}</small><b>${options.find(o=>o[0]===value)[1]}</b></button><div class="pick-list" id="${id}-list" role="listbox" aria-label="${label}" hidden>${options.map(([v,text],i)=>`<div class="pick-option" id="${id}-${i}" data-skin="cut" role="option" data-value="${v}" aria-selected="${v===value}" style="--i:${i}">${text}</div>`).join('')}</div></div>`;
function openPick(pick,open){const list=$('.pick-list',pick),now=$('.pick-now',pick);list.hidden=!open;now.setAttribute('aria-expanded',String(open));if(open){paint(list);hoverPick(pick,$$('.pick-option',pick).findIndex(o=>o.ariaSelected==='true'));}else now.removeAttribute('aria-activedescendant');}
function hoverPick(pick,index){const options=$$('.pick-option',pick);options.forEach((o,i)=>o.classList.toggle('at',i===index));$('.pick-now',pick).setAttribute('aria-activedescendant',options[index].id);}
function choosePick(pick,option){$$('.pick-option',pick).forEach(o=>o.setAttribute('aria-selected',String(o===option)));$('.pick-now b',pick).textContent=option.textContent;openPick(pick,false);pick.dispatchEvent(new CustomEvent('pick',{bubbles:true,detail:Number(option.dataset.value)}));}
document.addEventListener('pointerdown',e=>{$$('.pick').forEach(p=>{if(!p.contains(e.target)&&!$('.pick-list',p).hidden)openPick(p,false);});});
document.addEventListener('pointerover',e=>{const o=e.target.closest('.pick-option');if(o)hoverPick(o.closest('.pick'),$$('.pick-option',o.parentElement).indexOf(o));});
document.addEventListener('click',e=>{const pick=e.target.closest('.pick');if(!pick)return;const option=e.target.closest('.pick-option');if(option)choosePick(pick,option);else if(e.target.closest('.pick-now'))openPick(pick,$('.pick-list',pick).hidden);});
document.addEventListener('pick',e=>{if(e.target.id==='speed'){rate=e.detail;testAnimations.forEach(a=>a.updatePlaybackRate(rate));}});
// True when the key belonged to a wheel or a dropdown.
function controlKey(e){
 if(e.target.matches?.('.wheel')){const by={ArrowRight:2,ArrowUp:2,ArrowLeft:-2,ArrowDown:-2,PageUp:10,PageDown:-10}[e.key],to={Home:0,End:100}[e.key];if(by===undefined&&to===undefined)return false;e.preventDefault();seekWheel(to??wheelValue()+by);return true;}
 const pick=e.target.closest?.('.pick');if(!pick)return false;
 const options=$$('.pick-option',pick),open=!$('.pick-list',pick).hidden,at=options.findIndex(o=>o.classList.contains('at'));
 if(open&&['Escape','Tab'].includes(e.key)){openPick(pick,false);if(e.key==='Escape')e.preventDefault();return true;}
 if(open&&['Enter',' '].includes(e.key)){e.preventDefault();choosePick(pick,options[at]);return true;}
 if(['ArrowDown','ArrowUp','Home','End'].includes(e.key)){e.preventDefault();if(!open)openPick(pick,true);else hoverPick(pick,e.key==='Home'?0:e.key==='End'?options.length-1:Math.max(0,Math.min(options.length-1,at+(e.key==='ArrowDown'?1:-1))));return true;}
 return false;
}
function playTestMotion(action){motion=action;paused=false;cancelRig(testAnimations);testAnimations=animateRig($('#motion-actor'),action,{loop:action==='idle'||action==='thinking',speed:rate});$$('[data-motion]').forEach(b=>b.setAttribute('aria-pressed',String(b.dataset.motion===action)));$('[data-action=motion-play] span').textContent='Tạm dừng';cancelAnimationFrame(frameId);motionFrame();}
function motionFrame(){if(inspector!=='motion')return;const a=testAnimations[0];const time=a?Number(a.currentTime)||0:0;const duration=durationFor[motion];const p=motion==='idle'||motion==='thinking'?(time%duration)/duration:Math.min(time/duration,1);if($('#scrubber'))turnWheel(p*100);frameId=requestAnimationFrame(motionFrame);}
function closeInspector(){inspector=null;$('#inspector').hidden=true;cancelRig(testAnimations);testAnimations=[];cancelAnimationFrame(frameId);}
function pauseMotion(){paused=!paused;testAnimations.forEach(a=>paused?a.pause():a.play());$('[data-action=motion-play] span').textContent=paused?'Chạy':'Tạm dừng';}
function seekMotion(percent){paused=true;testAnimations.forEach(a=>{a.pause();a.currentTime=durationFor[motion]*percent/100;});$('[data-action=motion-play] span').textContent='Chạy';}
function savePalette(){try{localStorage.setItem(storageKey,JSON.stringify({colors}));storageOK=true;toast('Đã lưu màu.');}catch{storageOK=false;toast('Trình duyệt chặn lưu trữ nên màu chưa được lưu.');}}
async function copy(text){try{await navigator.clipboard.writeText(text);toast('Đã sao chép.');}catch{const field=document.createElement('textarea');field.value=text;field.style.cssText='position:fixed;left:0;bottom:0;width:1px;height:1px';document.body.append(field);field.select();let ok=false;try{ok=document.execCommand('copy');}catch{}field.remove();toast(ok?'Đã sao chép.':'Không sao chép được. Hãy chép mã thủ công.');}}
function moveObject(k,dx,dy){const el=$(`[data-object="${k}"]`),a=$('#artboard').getBoundingClientRect(),r=el.getBoundingClientRect();objectPositions[k][0]+=Math.max(a.left-r.left,Math.min(a.right-r.right,dx));objectPositions[k][1]+=Math.max(a.top-r.top,Math.min(a.bottom-r.bottom,dy));updateArtboard();}
function resetDocument(){cancelWork();fixed=[false,false,false];layout='split';beforePlan=null;step=0;objectPositions={title:[0,0],art:[0,0],footer:[0,0]};objectDeleted={title:false,art:false,footer:false};note='';noteDraft=null;history=[];batch=[];choice='split';bookTab='review';setMode('menu');}
document.addEventListener('click',async e=>{
 if(e.target.closest('.wordmark')){e.preventDefault();closeInspector();setMode('rest');return;}
 const b=e.target.closest('button');if(!b||b.id==='buddy')return;
 if(b.dataset.booktab){bookTab=b.dataset.booktab;renderPopup();$(`[data-booktab=${bookTab}]`)?.focus();return;}
 if(b.dataset.layout){choice=b.dataset.layout;renderPopup();$(`[data-layout=${choice}]`, $('#assistant-popup'))?.focus();return;}
 if(b.dataset.copy){await copy(b.dataset.copy);return;}
 if(b.dataset.motion){playTestMotion(b.dataset.motion);return;}
 const action=b.dataset.action;
 if(action==='menu'){closeInspector();setMode('menu');return;}
 if(action==='rest'){closeInspector();setMode('rest');$('#buddy').focus();return;}
 if(action==='ask'){closeInspector();setMode('ask');$('#ask-input').focus();return;}
 if(action==='review'){closeInspector();bookTab='review';thinking();return;}
 if(action==='layouts'){closeInspector();bookTab='layout';setMode('review');return;}
 if(action==='fix'){apply([0,1].filter(i=>!fixed[i]));return;}
 if(action==='use-layout'){apply([2]);return;}
 if(action==='stop'){stop();return;}
 if(action==='undo'){undo();return;}
 if(action==='board'){closeInspector();setMode('board');return;}
 if(action==='place-note'){const value=$('#note-input').value.trim();noteDraft=null;if(value!==note){boardPush();note=value;updateArtboard();status(value?'Đã thêm ghi chú.':'Đã xóa ghi chú.');}renderPopup();return;}
 if(action==='board-undo'){undoBoard();return;}
 if(action==='arm'){arm();return;}
 if(action==='palette'){displayPalette();return;}
 if(action==='motion'){displayMotion();return;}
 if(action==='close-inspector'){closeInspector();setMode('menu');return;}
 if(action==='background'){const dark=document.body.classList.toggle('dark');b.textContent=dark?'Nền sáng':'Nền tối';b.setAttribute('aria-pressed',String(dark));return;}
 if(action==='reset-palette'){colors={...defaults};applyColors();displayPalette();return;}
 if(action==='save-palette'){savePalette();return;}
 if(action==='motion-replay'){playTestMotion(motion);return;}
 if(action==='motion-play'){pauseMotion();return;}
 if(action==='error'){closeInspector();setMode('error');return;}
 if(action==='retry'){bookTab='review';thinking();return;}
});
document.addEventListener('submit',e=>{if(!e.target.matches('.ask-form'))return;e.preventDefault();if($('#ask-input').value.trim())thinking('reply');});
document.addEventListener('input',e=>{
 if(e.target.dataset.colorKey){const k=e.target.dataset.colorKey;colors[k]=e.target.value.toUpperCase();$('#hex-'+k).textContent=colors[k];applyColors();}
 if(e.target.id==='note-input')noteDraft=e.target.value;
});
document.addEventListener('change',e=>{
 if(e.target.id==='reduce-motion'){reduced=e.target.checked;applyReducedMotion();}
});
function applyReducedMotion(){document.body.classList.toggle('reduced',reduced);buddyMotion('idle',true);if(inspector==='motion')playTestMotion(motion);}
matchMedia('(prefers-reduced-motion: reduce)').addEventListener('change',e=>{reduced=e.matches;if($('#reduce-motion'))$('#reduce-motion').checked=reduced;applyReducedMotion();});
function clampBuddy(){const host=$('#assistant');if(host.style.left){host.style.left=Math.max(10,Math.min(stage.clientWidth-host.offsetWidth-10,parseFloat(host.style.left)))+'px';host.style.top=Math.max(44,Math.min(stage.clientHeight-host.offsetHeight-12,parseFloat(host.style.top)))+'px';}positionPopup();}
buddy.addEventListener('pointerdown',e=>{if(e.button!==0)return;const r=$('#assistant').getBoundingClientRect();buddyDrag={x:e.clientX,y:e.clientY,left:r.left-stage.getBoundingClientRect().left,top:r.top-stage.getBoundingClientRect().top,pointer:e.pointerId};dragMoved=false;buddy.setPointerCapture(e.pointerId);});
buddy.addEventListener('pointermove',e=>{if(!buddyDrag)return;const dx=e.clientX-buddyDrag.x,dy=e.clientY-buddyDrag.y;if(Math.hypot(dx,dy)>5){if(!dragMoved){dragMoved=true;cancelRig(buddyAnimations);$('#assistant-popup').hidden=true;buddy.classList.add('dragging');}const host=$('#assistant');host.style.right='auto';host.style.bottom='auto';host.style.left=Math.max(10,Math.min(stage.clientWidth-host.offsetWidth-10,buddyDrag.left+dx))+'px';host.style.top=Math.max(44,Math.min(stage.clientHeight-host.offsetHeight-12,buddyDrag.top+dy))+'px';if(!reduced){$('.buddy-art').style.transform=`rotate(${Math.max(-18,Math.min(18,dx/6))}deg) scale(.9,1.1)`;$('.buddy-art .tia-tail').style.transform=`rotate(${Math.max(-22,Math.min(22,-dx/5))}deg)`;}}});
function endBuddyDrag(){if(!buddyDrag)return;buddyDrag=null;$('#assistant-popup').hidden=false;$('.buddy-art').style.transform='';buddy.classList.remove('dragging');if(dragMoved){renderPopup();buddyMotion('splat');}}
buddy.addEventListener('pointerup',endBuddyDrag);
buddy.addEventListener('click',()=>{if(dragMoved){dragMoved=false;return;}closeInspector();setMode(mode==='rest'?'menu':'rest');if(mode==='menu')buddyMotion('hop');});
buddy.addEventListener('pointercancel',()=>{endBuddyDrag();dragMoved=false;});
stage.addEventListener('pointerdown',e=>{
 if(e.target.closest('.assistant,.inspector,.tools-rail'))return;
 if(['menu','done','stopped'].includes(mode)){setMode('rest');return;}
 if(mode==='drawing'&&e.button===0){e.preventDefault();const r=stage.getBoundingClientRect();points=[[e.clientX-r.left,e.clientY-r.top]];stage.setPointerCapture(e.pointerId);setTrail('');return;}
 const object=e.target.closest('.board-object');if(mode==='board'&&object&&e.button===0){selectedObject=object.dataset.object;objectDrag={key:selectedObject,lastX:e.clientX,lastY:e.clientY,before:snapshot(),moved:false};object.setPointerCapture(e.pointerId);object.focus();updateArtboard();e.preventDefault();}
});
stage.addEventListener('pointermove',e=>{
 if(points){const r=stage.getBoundingClientRect();points.push([e.clientX-r.left,e.clientY-r.top]);setTrail('M'+points.map(p=>p.map(Math.round).join(' ')).join('L'));}
 if(objectDrag){const dx=e.clientX-objectDrag.lastX,dy=e.clientY-objectDrag.lastY;objectDrag.moved ||= Math.abs(dx)+Math.abs(dy)>1;moveObject(objectDrag.key,dx,dy);objectDrag.lastX=e.clientX;objectDrag.lastY=e.clientY;}
});
stage.addEventListener('pointerup',()=>{
 if(objectDrag){if(objectDrag.moved)history.push(objectDrag.before);objectDrag=null;renderPopup();return;}
 if(!points)return;const ps=points;points=null;const a=ps[0],b=ps.at(-1);const distance=ps.slice(1).reduce((sum,p,i)=>sum+Math.hypot(p[0]-ps[i][0],p[1]-ps[i][1]),0);
 if(distance<10){setMode('ask');$('#ask-input').focus();return;}
 const closed=ps.length>8&&distance>120&&Math.hypot(a[0]-b[0],a[1]-b[1])<Math.min(50,Math.max(22,distance*.08));
 if(!closed){setTrail('');buddyMotion('confused');toast('Vòng chưa khép kín nên đã hủy. Hãy khoanh lại.');return;}
 const xs=ps.map(p=>p[0]),ys=ps.map(p=>p[1]);const fraction=(Math.max(...xs)-Math.min(...xs))*(Math.max(...ys)-Math.min(...ys))/(stage.clientWidth*stage.clientHeight);
 if(fraction>=.6){setMode('board');}else{bookTab='review';thinking();}
});
stage.addEventListener('pointercancel',()=>{points=null;setTrail('');if(objectDrag)restore(objectDrag.before);objectDrag=null;});
document.addEventListener('keydown',e=>{
 if(controlKey(e))return;
 if(e.key==='Escape'){e.preventDefault();if(mode==='applying'){stop();return;}if(inspector){closeInspector();setMode('rest');}else setMode('rest');buddy.focus();return;}
 if(e.target.matches?.('[data-booktab]')&&['ArrowLeft','ArrowRight','Home','End'].includes(e.key)){e.preventDefault();const tabs=['review','layout','color'];const index=tabs.indexOf(bookTab);bookTab=e.key==='Home'?'review':e.key==='End'?'color':tabs[(index+(e.key==='ArrowRight'?1:2))%3];renderPopup();$(`[data-booktab=${bookTab}]`).focus();return;}
 if(e.target.matches?.('input,textarea,select'))return;
 if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==='z'){e.preventDefault();mode==='board'?undoBoard():undo();return;}
 if(mode==='menu'&&!e.ctrlKey&&!e.metaKey&&!e.altKey){
  if(menuKeys[e.key]){e.preventDefault();$(`.menu-item[data-action=${menuKeys[e.key]}]`).click();return;}
  if(['ArrowDown','ArrowUp'].includes(e.key)){e.preventDefault();const items=$$('.menu-item'),i=items.indexOf(document.activeElement);items[e.key==='ArrowDown'?(i+1)%items.length:(i<=0?items.length:i)-1].focus();return;}
 }
 if(e.key.toLowerCase()==='c'&&!e.ctrlKey&&!e.metaKey&&!e.altKey){e.preventDefault();arm();return;}
 if(mode==='board'&&e.target.closest?.('.board-object')){
  selectedObject=e.target.closest('.board-object').dataset.object;
  if(['ArrowLeft','ArrowRight','ArrowUp','ArrowDown'].includes(e.key)){e.preventDefault();boardPush();const d=e.shiftKey?10:2;moveObject(selectedObject,e.key==='ArrowRight'?d:e.key==='ArrowLeft'?-d:0,e.key==='ArrowDown'?d:e.key==='ArrowUp'?-d:0);renderPopup();}
  if(e.key==='Delete'||e.key==='Backspace'){e.preventDefault();boardPush();objectDeleted[selectedObject]=true;updateArtboard();renderPopup();}
 }
});
addEventListener('resize',()=>requestAnimationFrame(clampBuddy));
addEventListener('blur',()=>{points=null;setTrail('');if(objectDrag)restore(objectDrag.before);objectDrag=null;endBuddyDrag();});
window.FuseToyetic={getState:()=>({rate,mode,bookTab,choice,layout,fixed:[...fixed],step,colors:{...colors},inspector,motion,reduced,positions:structuredClone(objectPositions),deleted:{...objectDeleted}}),reset:resetDocument,seek:seekMotion};
applyColors();document.body.classList.toggle('reduced',reduced);renderPopup();updateArtboard();buddyMotion('idle',true);
if(!storageOK)toast('Trình duyệt chặn lưu trữ nên màu đã chọn sẽ không được giữ lại.');
})();
