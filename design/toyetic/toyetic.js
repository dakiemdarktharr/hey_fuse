'use strict';
(() => {
const $=(s,r=document)=>r.querySelector(s), $$=(s,r=document)=>[...r.querySelectorAll(s)];
const esc=s=>String(s).replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const defaults={paper:'#F4F0E6',iron:'#252421',orange:'#FF5C00'};
const storageKey='fuse-toyetic-v1';
let colors={...defaults},feedback='',mode='menu',bookTab='review',choice='split',layout='split';
let fixed=[false,false,false],beforePlan=null,step=0,workTimer=null,toastTimer=null,generation=0;
let reduced=matchMedia('(prefers-reduced-motion: reduce)').matches,paused=false,rate=1,motion='hop',inspector=null,frameId=0;
let objectPositions={title:[0,0],art:[0,0],footer:[0,0]},objectDeleted={title:false,art:false,footer:false},selectedObject='title',note='',noteDraft=null,history=[];
const stage=$('#desktop'),buddy=$('#buddy');
let question='',points=null,buddyDrag=null,objectDrag=null,dragMoved=false;
let buddyAnimations=[],testAnimations=[],buddyFinish=null;
let storageOK=true;
try{const data=JSON.parse(localStorage.getItem(storageKey)||'null');if(data){for(const k of Object.keys(defaults))if(/^#[0-9a-f]{6}$/i.test(data.colors?.[k]))colors[k]=data.colors[k].toUpperCase();feedback=typeof data.feedback==='string'?data.feedback.slice(0,1000):'';}}catch{storageOK=false;}
const poseFor={idle:'idle',hop:'happy',splat:'idle',stretch:'listening',spin:'happy',thinking:'thinking',point:'pointing',confused:'confused',talk:'talking'};
const motionNames={idle:'Nghỉ',hop:'Bật nhảy',splat:'Bẹp & bật',stretch:'Vươn dài',spin:'Xoay',thinking:'Nghĩ',point:'Chỉ điểm',confused:'Bối rối'};
const recipes={idle:'2.4 s / thở nhẹ · dây trễ 100 ms',hop:'920 ms / nén → bật → rơi → đàn hồi',splat:'1.1 s / mềm xuống → giữ → lấy lại dáng',stretch:'900 ms / vươn người → vượt nhẹ → trở về',spin:'1.1 s / lấy đà → xoay → ổn định',thinking:'1.8 s / nghiêng đầu · dây ngòi chuyển động',point:'760 ms / hướng mắt → vươn → thu về',confused:'1.2 s / ngập ngừng · dây thành dấu hỏi'};
const durationFor={idle:2400,hop:920,splat:1100,stretch:900,spin:1100,thinking:1800,point:760,confused:1200,talk:900};
const button=(action,text,cls='soft-button',more='')=>`<button type="button" class="${cls}" data-action="${action}" ${more}>${text}</button>`;
const icon=d=>`<svg viewBox="0 0 24 24" aria-hidden="true">${d}</svg>`;
const icons={
 ask:icon('<path d="M4 5h16v11H11l-5 4v-4H4z"/>'),
 review:icon('<circle cx="10.5" cy="10.5" r="6.5"/><path d="M15.5 15.5 21 21"/>'),
 layouts:icon('<path d="M4 4h16v16H4zM4 10h16M11 10v10"/>'),
 board:icon('<path d="M4 20l1-5L16 4l4 4L9 19z"/>'),
 arm:icon('<path d="M18 6.5A8 8 0 1 0 20 12" stroke-dasharray="3.2 3.6"/>'),
 send:icon('<path d="M12 20V4M5 11l7-7 7 7"/>')};
const menuKeys={1:'ask',2:'review',3:'layouts',4:'board'};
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
 if(next==='rest'||next==='menu')$('.artboard').classList.remove('marked');
 renderPopup();updateArtboard();
 if(animate){const action=moodForMode();buddyMotion(action,['idle','thinking','talk'].includes(action));}
}
function book(title,content,{tabs=false,eyebrow='TIA’S LITTLE NOTEBOOK'}={}){return `<section class="notebook paper-grain">${rings()}<div class="book-heading"><span class="eyebrow">${eyebrow}</span>${button('menu','×','mini-close','aria-label="Quay về menu"')}</div><h2>${title}</h2>${tabs?`<div class="book-tabs" role="tablist" aria-label="Nội dung sổ tay">${[['review','Nhìn kỹ'],['layout','Bố cục'],['color','Bảng màu']].map(([k,label])=>`<button role="tab" data-booktab="${k}" id="booktab-${k}" aria-selected="${bookTab===k}" tabindex="${bookTab===k?0:-1}" aria-controls="book-content">${label}</button>`).join('')}</div>`:''}<div class="book-content" ${tabs?`id="book-content" role="tabpanel" aria-labelledby="booktab-${bookTab}"`:''}>${content}</div></section>`;}
function renderPopup(){
 let html='';
 if(mode==='menu')html=`<nav class="cut-menu" aria-label="Menu Tia"><div class="menu-header">HEY, DESIGNER.<span>LET’S MAKE IT.</span></div>${[['ask','Hỏi Tia','1'],['review','Soi thiết kế','2'],['layouts','Thử bố cục','3'],['board','Phác ý tưởng','4'],['arm','Khoanh vùng','C']].map(([a,label,key],i)=>`<button class="menu-item ${i===1?'featured':''}" data-action="${a}" style="--i:${i};--tilt:${[-2,-.8,-1.8,-.6,-1.6][i]}deg" aria-keyshortcuts="${key}"><span class="menu-icon" aria-hidden="true">${icons[a]}</span><span class="menu-name">${label}</span><span class="menu-key" aria-hidden="true">${key}</span></button>`).join('')}<div class="menu-foot"><span>nhỏ thôi. đủ dùng.</span>${button('rest','Thu gọn ↘','')}</div></nav>`;
 if(mode==='thinking')html=`<div class="thinking-card">Để mình nhìn kỹ<span class="dots" aria-hidden="true"><i></i><i></i><i></i></span><small>Khoảng cách, bố cục, độ rõ của chữ.</small>${button('rest','Dừng','soft-button','style="margin-top:9px;font-size:10px;min-height:27px;padding:4px 8px"')}</div>`;
 if(mode==='ask')html=book('Có Tia <em>ở đây.</em>',`<p>Bạn muốn thay đổi điều gì trên poster này?</p><form class="ask-form"><input id="ask-input" aria-label="Câu hỏi cho Tia" placeholder="Làm bố cục này thoáng hơn…" required maxlength="300"><button class="solid-button" type="submit" aria-label="Gửi câu hỏi">${icons.send}</button></form><p class="tiny-copy">TRẢ LỜI MẪU / KHÔNG KẾT NỐI AI</p>`);
 if(mode==='reply')html=book('Bớt một chút.<br><em>Rõ thêm nhiều.</em>',`<p class="answer-quote">${esc(question||'Cho bài có thêm khoảng thở.')}</p><p>Trên poster mẫu, mình sẽ làm rõ dòng nguồn, căn lại chân trang và thử bố cục có một điểm nhấn chính.</p><div class="button-row">${button('layouts','Xem 3 bố cục ↗','solid-button')}${button('review','Chỉ chỗ sửa')}</div><p class="tiny-copy">PHẢN HỒI MINH HỌA CHO POSTER MẪU</p>`);
 if(mode==='review'){
  let content='';
  if(bookTab==='review')content=`<p>Bài đã có cá tính. Mình thấy hai chỗ có thể gọn hơn.</p><div class="review-note"><span class="review-number">01</span><div><b>Dòng cuối hơi chìm.</b><p>Tăng độ tương phản để đọc dễ hơn.</p></div></div><div class="review-note"><span class="review-number">02</span><div><b>Hai dòng chưa cùng chân.</b><p>Căn lại để bài có một trục rõ ràng.</p></div></div><div class="button-row">${button('marks',$('.artboard').classList.contains('marked')?'Bỏ đánh dấu':'Đánh dấu trên bài','soft-button',`aria-pressed="${$('.artboard').classList.contains('marked')}"`)}${button('plan','Xem lượt sửa','solid-button')}</div>`;
  if(bookTab==='layout')content=`<p>Cùng câu chuyện, ba nhịp đọc. Chọn một nhịp rồi xem trước lượt sửa.</p><div class="layout-choices">${[['split','Đối thoại'],['center','Tập trung'],['type','Chữ dẫn đầu']].map(([k,n])=>`<button class="layout-card" data-layout="${k}" aria-pressed="${choice===k}"><span class="layout-thumb ${k}"><i></i><i></i></span><b>${n}</b></button>`).join('')}</div><div class="button-row">${button('plan','Thử bố cục này →','solid-button')}</div><p class="tiny-copy">CHỈ ĐỔI POSTER SAU KHI BẠN DUYỆT</p>`;
  if(bookTab==='color')content=`<p>Bảng màu gợi ý cho <b>poster</b>: giấy ấm, xanh mực và một điểm vàng olive.</p><div class="mini-swatches">${['#EFEEE5','#373D36','#C7D27B','#A6B66C'].map(c=>`<button data-copy="${c}" aria-label="Sao chép mã ${c}"><i style="background:${c}"></i>${c}</button>`).join('')}</div><p>Bấm một ô để sao chép mã HEX.</p>${button('palette','Chỉnh bảng màu của Fuse ↗','soft-button full-button')}`;
  html=book('Một chút <em>tinh chỉnh.</em>',content,{tabs:true});
 }
 if(['plan','applying','done','stopped'].includes(mode)){
  const title={plan:'Một lượt.<br><em>Ba thay đổi.</em>',applying:'Đang sửa.<br><em>Bạn cứ nhìn.</em>',done:'Ổn hơn <em>rồi đấy.</em>',stopped:'Dừng ở <em>đây nhé.</em>'}[mode];
  html=book(title,`<ol class="plan-steps">${['Làm rõ dòng chân trang.','Căn hai dòng cùng một trục.','Áp dụng bố cục đã chọn.'].map((s,i)=>`<li class="${i<step&&mode!=='plan'?'done':mode==='applying'&&i===step?'working':''}"><i>${i<step&&mode!=='plan'?'✓':i+1}</i>${s}</li>`).join('')}</ol><p class="plan-status">${mode==='plan'?'Bạn duyệt một lần, hoàn tác cả lượt.':mode==='applying'?`Đang sửa ${step+1}/3 · Esc để dừng.`:mode==='done'?'Đã sửa đủ 3 bước trên poster mẫu.':`Đã dừng sau ${step} bước. Phần đã sửa vẫn hoàn tác được.`}</p><div class="button-row">${mode==='plan'?button('apply','Sửa cả 3 chỗ','solid-button')+button('layouts','Quay lại'):mode==='applying'?button('stop','Dừng lượt sửa'):button('keep','Giữ kết quả','solid-button')+button('undo','Hoàn tác cả lượt')}</div>`);
 }
 if(mode==='board')html=book('Cho ý tưởng<br><em>một chỗ đứng.</em>',`<p>Kéo vật thể trên poster hoặc chọn bên dưới rồi dùng phím mũi tên.</p><div class="board-objects">${[['title','Chữ'],['art','Hình'],['footer','Dòng cuối']].map(([k,label])=>`<button data-object-choice="${k}" aria-pressed="${selectedObject===k}" ${objectDeleted[k]?'disabled':''}>${label}</button>`).join('')}</div><textarea id="note-input" class="note-input" aria-label="Ghi chú trên poster" maxlength="160" placeholder="Ví dụ: cho hình nhỏ lại để chữ thở…">${esc(noteDraft??note)}</textarea><div class="button-row">${button('place-note','Đặt ghi chú','solid-button')}${button('delete-object','Xóa vật thể')}${button('board-undo','Hoàn tác','soft-button',history.length?'':'disabled')}</div><p class="tiny-copy">BẢN THAM CHIẾU / KHÔNG SỬA APP THẬT</p>`);
 if(mode==='error')html=book('Kết nối đang<br><em>nghỉ một nhịp.</em>',`<p>Đây là lỗi giả lập. Trong app thật, nếu chưa đăng nhập Claude Code, mở Terminal và chạy <code>claude</code> để đăng nhập.</p><div class="button-row">${button('retry','Thử lại','solid-button')}${button('rest','Để sau')}</div>`);
 const popup=$('#assistant-popup'),kind=/class="([\w-]+)/.exec(html)?.[1]||'',active=document.activeElement,hadFocus=popup.contains(active),was=active?.dataset?.action;
 popup.classList.toggle('still',!!kind&&popup.dataset.kind===kind);popup.dataset.kind=kind;popup.innerHTML=html;
 if(hadFocus)(was&&$(`[data-action="${was}"]:not(:disabled)`,popup)||$('.solid-button',popup)||$('.menu-item',popup)||$('.soft-button',popup)||$('#buddy')).focus({preventScroll:true});
 const caption=$('#buddy-caption');caption.hidden=!['rest','menu'].includes(mode);caption.textContent=mode==='rest'?'mình ở đây nhé.':'cần mình không?';
 requestAnimationFrame(()=>{positionPopup();spaceReadout();});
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
 if(side==='beside')$('#buddy-caption').hidden=true;
}
function spaceReadout(){const p=$('#assistant-popup'),b=$('#assistant');const area=stage.clientWidth*stage.clientHeight;const used=(p.firstElementChild?p.offsetWidth*p.offsetHeight:0)+b.offsetWidth*b.offsetHeight;$('#space-readout').textContent=inspector?'Phòng thử thiết kế · không phải UI thường trực.':`Fuse chiếm khoảng ${Math.max(1,Math.round(used/area*100))}% vùng làm việc.`;}
function snapshot(){return {fixed:[...fixed],layout,positions:structuredClone(objectPositions),deleted:{...objectDeleted},note};}
function restore(s){fixed=[...s.fixed];layout=s.layout;objectPositions=structuredClone(s.positions);objectDeleted={...s.deleted};note=s.note;updateArtboard();}
function updateArtboard(){const a=$('#artboard');a.dataset.layout=layout;fixed.forEach((v,i)=>a.classList.toggle('fixed-'+(i+1),v));a.classList.toggle('board-mode',mode==='board');$$('.board-object').forEach(el=>{const k=el.dataset.object;el.hidden=objectDeleted[k];el.style.translate=objectPositions[k].map(v=>v+'px').join(' ');el.tabIndex=mode==='board'?0:-1;el.classList.toggle('selected',mode==='board'&&k===selectedObject);});$('.poster-note').hidden=!note;$('.poster-note').textContent=note;}
function thinking(next='review'){cancelWork();setMode('thinking');const gen=generation;workTimer=setTimeout(()=>{if(gen!==generation)return;setMode(next);status('Tia đã có gợi ý.');},reduced?100:900);}
function apply(){cancelWork();$('.artboard').classList.remove('marked');beforePlan=snapshot();step=0;setMode('applying');const gen=generation;const tick=()=>{workTimer=setTimeout(()=>{if(gen!==generation)return;fixed[step]=true;if(step===2)layout=choice;step++;updateArtboard();if(step===3){setMode('done');status('Đã sửa xong 3 bước. Có thể hoàn tác cả lượt.');}else{renderPopup();tick();}},reduced?160:730);};tick();}
function stop(){cancelWork();mode='stopped';renderPopup();buddyMotion('idle',true);status(`Đã dừng sau ${step} bước.`);}
function undo(){if(!beforePlan){toast('Chưa có lượt sửa để hoàn tác.');return;}cancelWork();restore(beforePlan);beforePlan=null;step=0;bookTab='review';setMode('review');toast('Đã hoàn tác cả lượt.');}
function boardPush(){history.push(snapshot());if(history.length>25)history.shift();}
function undoBoard(){if(history.length){noteDraft=null;restore(history.pop());renderPopup();toast('Đã hoàn tác trên board.');}}
function setTrail(d){$$('.lasso-layer path').forEach(p=>p.setAttribute('d',d));}
function arm(){closeInspector();setMode('drawing');buddyMotion('stretch');status('Kéo một vòng kín trên tài liệu mẫu.');}
function displayPalette(){
 cancelAnimationFrame(frameId);inspector='palette';setMode('rest');const box=$('#inspector-body');$('#inspector').hidden=false;
 box.innerHTML=`<div class="inspector-head"><div><div class="eyebrow">COLOR INTERPRETATION / 01</div><h2>Giấy. Gang.<br>Một tia <span style="color:var(--orange)">cam.</span></h2></div>${button('close-inspector','×','mini-close','aria-label="Đóng bảng màu"')}</div><p>Trắng có chút ấm của bìa giấy, đen đặc như gang đúc, cam sáng và gắt. Bấm từng ô để chỉnh trực tiếp.</p>${[['paper','Trắng cardboard','ấm, khô, không trắng xanh'],['iron','Đen gang','đậm, hơi ấm, không đen tuyệt đối'],['orange','Cam neon','rõ, gọn, dùng ở điểm cần chú ý']].map(([k,n,d])=>`<div class="color-row"><input type="color" id="color-${k}" data-color-key="${k}" value="${colors[k]}" aria-label="${n}"><div><label for="color-${k}">${n}</label><code id="hex-${k}">${colors[k]}</code><small>${d}</small></div></div>`).join('')}<div class="color-ratio" aria-label="Tỷ lệ gợi ý: 70 phần giấy, 23 phần gang, 7 phần cam"><span></span><span></span><span></span></div><p>Gợi ý tỷ lệ 70 / 23 / 7 trong phần UI của Fuse.</p><div class="contrast-readout" id="contrast-readout"></div><div class="mini-brand"><span class="wordmark">fu<span>s</span>e<span class="brand-stop">.</span></span><span class="app-icon">${tia()}</span></div><label for="feedback" style="font-size:11px">Bạn muốn chỉnh sắc độ hay cảm giác gì?</label><textarea id="feedback" class="feedback-input" maxlength="1000" placeholder="Ví dụ: trắng lạnh hơn, gang tối hơn, cam ngả đỏ…">${esc(feedback)}</textarea><div class="button-row">${button('save-palette','Lưu bản mình thích','solid-button')}${button('reset-palette','Màu ban đầu')}${button('export','Xuất lựa chọn ↓')}${button('copy-palette','Sao chép HEX')}</div><p class="tiny-copy">MÀU ĐANG LÀ ĐỀ XUẤT / CHƯA CHỐT THAY BẠN</p>`;
 contrastReadout();spaceReadout();
}
function luminance(hex){const a=hex.slice(1).match(/../g).map(v=>parseInt(v,16)/255).map(v=>v<=.04045?v/12.92:((v+.055)/1.055)**2.4);return .2126*a[0]+.7152*a[1]+.0722*a[2];}
function contrast(a,b){const x=luminance(a),y=luminance(b);return (Math.max(x,y)+.05)/(Math.min(x,y)+.05);}
function contrastReadout(){if(!$('#contrast-readout'))return;const paper=contrast(colors.iron,colors.paper),orange=contrast(colors.iron,colors.orange);$('#contrast-readout').innerHTML=`Chữ gang / giấy: <b>${paper.toFixed(2)}:1</b><br>Chữ gang / cam: <b>${orange.toFixed(2)}:1</b><br><span>${Math.min(paper,orange)>=4.5?'Hai cặp chữ chính đạt mức 4.5:1.':'Cặp chữ dưới 4.5:1 cần chỉnh để dễ đọc.'}</span>`;}
function applyColors(){for(const[k,v]of Object.entries(colors))document.documentElement.style.setProperty('--'+k,v);contrastReadout();}
function displayMotion(){inspector='motion';setMode('rest');const box=$('#inspector-body');$('#inspector').hidden=false;box.innerHTML=`<div class="inspector-head"><div><div class="eyebrow">TIA / SQUASH, STRETCH & PLAY</div><h2>Nhỏ mà<br><em>có võ.</em></h2></div>${button('close-inspector','×','mini-close','aria-label="Đóng phòng thử motion"')}</div><p>Lấy đà trước khi bật. Cơ thể nén–giãn; dây ngòi chậm hơn một nhịp. Không nảy liên tục khi đang làm việc.</p><div class="motion-sandbox"><span class="motion-label">96 PX / ${motionNames[motion]?.toUpperCase()}</span><div class="motion-actor" id="motion-actor"></div></div><div class="motion-actions">${Object.entries(motionNames).map(([k,n])=>`<button data-motion="${k}" aria-pressed="${motion===k}">${n}</button>`).join('')}</div><div class="motion-playback">${button('motion-play','Ⅱ Dừng','')} ${button('motion-replay','↺ Phát lại','')}<label for="speed">Tốc độ</label><select id="speed">${[.25,.5,1,1.5].map(n=>`<option value="${n}" ${rate===n?'selected':''}>${n}×</option>`).join('')}</select></div><div class="scrubber"><span>0</span><input id="scrubber" type="range" min="0" max="100" value="0" aria-label="Vị trí trong chuyển động"><output id="time-readout">0%</output></div><div class="size-proof">${[32,40,64].map(n=>`<figure><span class="size-tia" style="width:${n}px;height:${n}px">${tia()}</span><figcaption>${n}px</figcaption></figure>`).join('')}</div><p class="motion-recipe" id="recipe">${recipes[motion]}</p><label class="toggle"><input type="checkbox" id="reduce-motion" ${reduced?'checked':''}>Giảm chuyển động</label><div class="button-row">${button('buddy-hop','Cho Tia thử luôn ↗','solid-button')}${button('error','Thử lúc gặp lỗi')}</div><p class="tiny-copy">SVG GỐC / CHUYỂN ĐỘNG NHIỀU LỚP, KHÔNG PHẢI 3D</p>`;playTestMotion(motion);spaceReadout();}
function playTestMotion(action){motion=action;paused=false;cancelRig(testAnimations);testAnimations=animateRig($('#motion-actor'),action,{loop:action==='idle'||action==='thinking',speed:rate});$$('[data-motion]').forEach(b=>b.setAttribute('aria-pressed',String(b.dataset.motion===action)));$('.motion-label').textContent='96 PX / '+motionNames[action].toUpperCase();$('#recipe').textContent=recipes[action];$('[data-action=motion-play]').textContent='Ⅱ Dừng';cancelAnimationFrame(frameId);motionFrame();}
function motionFrame(){if(inspector!=='motion')return;const a=testAnimations[0];const time=a?Number(a.currentTime)||0:0;const duration=durationFor[motion];const p=motion==='idle'||motion==='thinking'?(time%duration)/duration:Math.min(time/duration,1);if($('#scrubber')){$('#scrubber').value=Math.round(p*100);$('#time-readout').textContent=Math.round(p*100)+'%';}frameId=requestAnimationFrame(motionFrame);}
function closeInspector(){inspector=null;$('#inspector').hidden=true;cancelRig(testAnimations);testAnimations=[];cancelAnimationFrame(frameId);spaceReadout();}
function pauseMotion(){paused=!paused;testAnimations.forEach(a=>paused?a.pause():a.play());$('[data-action=motion-play]').textContent=paused?'▶ Chạy':'Ⅱ Dừng';}
function seekMotion(percent){paused=true;testAnimations.forEach(a=>{a.pause();a.currentTime=durationFor[motion]*percent/100;});$('[data-action=motion-play]').textContent='▶ Chạy';}
function savePalette(){try{localStorage.setItem(storageKey,JSON.stringify({colors,feedback}));storageOK=true;toast('Đã lưu bảng màu trong trình duyệt này.');}catch{storageOK=false;toast('Trình duyệt chặn lưu trữ. Bấm Xuất lựa chọn để giữ bản này.');}}
function exportChoice(){const data={direction:'toyetic',mascot:'tia',colors,feedback,motion:{selected:motion,rate,reduced},status:'palette pending user review'};const url=URL.createObjectURL(new Blob([JSON.stringify(data,null,2)],{type:'application/json'}));const a=document.createElement('a');a.href=url;a.download='fuse-tia-toyetic-choice.json';a.click();setTimeout(()=>URL.revokeObjectURL(url),2000);toast('Đã tạo tệp lựa chọn.');}
async function copy(text){try{await navigator.clipboard.writeText(text);toast('Đã sao chép.');}catch{const field=document.createElement('textarea');field.value=text;field.style.cssText='position:fixed;left:0;bottom:0;width:1px;height:1px';document.body.append(field);field.select();let ok=false;try{ok=document.execCommand('copy');}catch{}field.remove();toast(ok?'Đã sao chép.':'Không sao chép được. Mã màu vẫn hiển thị trong bảng màu.');}}
function moveObject(k,dx,dy){const el=$(`[data-object="${k}"]`),a=$('#artboard').getBoundingClientRect(),r=el.getBoundingClientRect();objectPositions[k][0]+=Math.max(a.left-r.left,Math.min(a.right-r.right,dx));objectPositions[k][1]+=Math.max(a.top-r.top,Math.min(a.bottom-r.bottom,dy));updateArtboard();}
function resetDocument(){cancelWork();fixed=[false,false,false];layout='split';beforePlan=null;step=0;objectPositions={title:[0,0],art:[0,0],footer:[0,0]};objectDeleted={title:false,art:false,footer:false};note='';noteDraft=null;history=[];$('.artboard').classList.remove('marked');setMode('menu');}
document.addEventListener('click',async e=>{
 if(e.target.closest('.wordmark')){e.preventDefault();closeInspector();setMode('rest');return;}
 const b=e.target.closest('button');if(!b||b.id==='buddy')return;
 if(b.dataset.booktab){bookTab=b.dataset.booktab;renderPopup();$(`[data-booktab=${bookTab}]`)?.focus();return;}
 if(b.dataset.layout){choice=b.dataset.layout;renderPopup();$(`[data-layout=${choice}]`, $('#assistant-popup'))?.focus();return;}
 if(b.dataset.copy){await copy(b.dataset.copy);return;}
 if(b.dataset.motion){playTestMotion(b.dataset.motion);return;}
 if(b.dataset.objectChoice){selectedObject=b.dataset.objectChoice;updateArtboard();renderPopup();$(`[data-object="${selectedObject}"]`).focus();return;}
 const action=b.dataset.action;
 if(action==='menu'){closeInspector();setMode('menu');return;}
 if(action==='rest'){closeInspector();setMode('rest');$('#buddy').focus();return;}
 if(action==='ask'){closeInspector();setMode('ask');$('#ask-input').focus();return;}
 if(action==='review'){closeInspector();bookTab='review';thinking();return;}
 if(action==='layouts'){closeInspector();bookTab='layout';setMode('review');return;}
 if(action==='marks'){$('.artboard').classList.toggle('marked');renderPopup();buddyMotion('point');return;}
 if(action==='plan'){step=0;setMode('plan');return;}
 if(action==='apply'){apply();return;}
 if(action==='stop'){stop();return;}
 if(action==='undo'){undo();return;}
 if(action==='keep'){setMode('rest');toast('Đã giữ kết quả trên poster mẫu.');return;}
 if(action==='board'){closeInspector();setMode('board');return;}
 if(action==='select'){selectedObject='title';if(mode==='board')updateArtboard();else toast('Bấm Phác ý tưởng để kéo và chú thích các vật thể.');return;}
 if(action==='place-note'){const value=$('#note-input').value.trim();noteDraft=null;if(value!==note){boardPush();note=value;updateArtboard();toast(value?'Đã đặt ghi chú lên poster.':'Đã gỡ ghi chú.');}renderPopup();return;}
 if(action==='delete-object'){if(!objectDeleted[selectedObject]){boardPush();objectDeleted[selectedObject]=true;updateArtboard();renderPopup();toast('Đã xóa vật thể trên bản mẫu. Có thể hoàn tác.');}return;}
 if(action==='board-undo'){undoBoard();return;}
 if(action==='arm'){arm();return;}
 if(action==='palette'){displayPalette();return;}
 if(action==='motion'){displayMotion();return;}
 if(action==='close-inspector'){closeInspector();setMode('menu');return;}
 if(action==='background'){const dark=document.body.classList.toggle('dark');b.textContent=dark?'Nền sáng':'Nền tối';b.setAttribute('aria-pressed',String(dark));return;}
 if(action==='focus'){const on=document.body.classList.toggle('focus-mode');b.textContent=on?'Thoát tập trung':'Tập trung';b.setAttribute('aria-pressed',String(on));closeInspector();setMode('rest');clampBuddy();return;}
 if(action==='reset-palette'){colors={...defaults};applyColors();displayPalette();return;}
 if(action==='save-palette'){savePalette();return;}
 if(action==='copy-palette'){await copy(`Tia / Toyetic\nTrắng cardboard ${colors.paper}\nĐen gang ${colors.iron}\nCam neon ${colors.orange}\nMuốn chỉnh: ${feedback||'chưa ghi chú'}`);return;}
 if(action==='export'){exportChoice();return;}
 if(action==='motion-play'){pauseMotion();return;}
 if(action==='motion-replay'){playTestMotion(motion);return;}
 if(action==='buddy-hop'){buddyMotion(motion);return;}
 if(action==='error'){closeInspector();setMode('error');return;}
 if(action==='retry'){bookTab='review';thinking();return;}
});
document.addEventListener('submit',e=>{if(!e.target.matches('.ask-form'))return;e.preventDefault();question=$('#ask-input').value.trim();if(question)thinking('reply');});
document.addEventListener('input',e=>{
 if(e.target.dataset.colorKey){const k=e.target.dataset.colorKey;colors[k]=e.target.value.toUpperCase();$('#hex-'+k).textContent=colors[k];applyColors();}
 if(e.target.id==='note-input')noteDraft=e.target.value;
 if(e.target.id==='feedback')feedback=e.target.value;
 if(e.target.id==='scrubber')seekMotion(Number(e.target.value));
});
document.addEventListener('change',e=>{
 if(e.target.id==='speed'){rate=Number(e.target.value);testAnimations.forEach(a=>a.updatePlaybackRate(rate));}
 if(e.target.id==='reduce-motion'){reduced=e.target.checked;applyReducedMotion();}
});
function applyReducedMotion(){document.body.classList.toggle('reduced',reduced);buddyMotion('idle',true);if(inspector==='motion')playTestMotion(motion);}
matchMedia('(prefers-reduced-motion: reduce)').addEventListener('change',e=>{reduced=e.matches;if($('#reduce-motion'))$('#reduce-motion').checked=reduced;applyReducedMotion();});
function clampBuddy(){const host=$('#assistant');if(host.style.left){host.style.left=Math.max(10,Math.min(stage.clientWidth-host.offsetWidth-10,parseFloat(host.style.left)))+'px';host.style.top=Math.max(44,Math.min(stage.clientHeight-host.offsetHeight-12,parseFloat(host.style.top)))+'px';}positionPopup();spaceReadout();}
buddy.addEventListener('pointerdown',e=>{if(e.button!==0)return;const r=$('#assistant').getBoundingClientRect();buddyDrag={x:e.clientX,y:e.clientY,left:r.left-stage.getBoundingClientRect().left,top:r.top-stage.getBoundingClientRect().top,pointer:e.pointerId};dragMoved=false;buddy.setPointerCapture(e.pointerId);});
buddy.addEventListener('pointermove',e=>{if(!buddyDrag)return;const dx=e.clientX-buddyDrag.x,dy=e.clientY-buddyDrag.y;if(Math.hypot(dx,dy)>5){if(!dragMoved){dragMoved=true;cancelRig(buddyAnimations);$('#assistant-popup').hidden=true;$('#buddy-caption').hidden=true;buddy.classList.add('dragging');}const host=$('#assistant');host.style.right='auto';host.style.bottom='auto';host.style.left=Math.max(10,Math.min(stage.clientWidth-host.offsetWidth-10,buddyDrag.left+dx))+'px';host.style.top=Math.max(44,Math.min(stage.clientHeight-host.offsetHeight-12,buddyDrag.top+dy))+'px';if(!reduced){$('.buddy-art').style.transform=`rotate(${Math.max(-18,Math.min(18,dx/6))}deg) scale(.9,1.1)`;$('.buddy-art .tia-tail').style.transform=`rotate(${Math.max(-22,Math.min(22,-dx/5))}deg)`;}}});
function endBuddyDrag(){if(!buddyDrag)return;buddyDrag=null;$('#assistant-popup').hidden=false;$('.buddy-art').style.transform='';buddy.classList.remove('dragging');if(dragMoved){renderPopup();buddyMotion('splat');}}
buddy.addEventListener('pointerup',endBuddyDrag);
buddy.addEventListener('click',()=>{if(dragMoved){dragMoved=false;return;}closeInspector();setMode(mode==='rest'?'menu':'rest');if(mode==='menu')buddyMotion('hop');});
buddy.addEventListener('pointercancel',()=>{endBuddyDrag();dragMoved=false;});
stage.addEventListener('pointerdown',e=>{
 if(e.target.closest('.assistant,.inspector,.tools-rail'))return;
 if(mode==='menu'){setMode('rest');return;}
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
 if(!closed){setTrail('');buddyMotion('confused');toast('Vòng chưa khép, mình đã hủy. Bạn khoanh lại nhé.');return;}
 const xs=ps.map(p=>p[0]),ys=ps.map(p=>p[1]);const fraction=(Math.max(...xs)-Math.min(...xs))*(Math.max(...ys)-Math.min(...ys))/(stage.clientWidth*stage.clientHeight);
 if(fraction>=.6){setMode('board');toast('Vùng lớn: mở board tham chiếu.');}else{bookTab='review';thinking();}
});
stage.addEventListener('pointercancel',()=>{points=null;setTrail('');if(objectDrag)restore(objectDrag.before);objectDrag=null;});
document.addEventListener('keydown',e=>{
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
  if(['ArrowLeft','ArrowRight','ArrowUp','ArrowDown'].includes(e.key)){e.preventDefault();boardPush();const d=e.shiftKey?10:2;moveObject(selectedObject,e.key==='ArrowRight'?d:e.key==='ArrowLeft'?-d:0,e.key==='ArrowDown'?d:e.key==='ArrowUp'?-d:0);const b=$('[data-action=board-undo]');if(b)b.disabled=false;}
  if(e.key==='Delete'||e.key==='Backspace'){e.preventDefault();boardPush();objectDeleted[selectedObject]=true;updateArtboard();renderPopup();}
 }
});
addEventListener('resize',()=>requestAnimationFrame(clampBuddy));
addEventListener('blur',()=>{points=null;setTrail('');if(objectDrag)restore(objectDrag.before);objectDrag=null;endBuddyDrag();});
window.FuseToyetic={getState:()=>({mode,bookTab,choice,layout,fixed:[...fixed],step,colors:{...colors},inspector,motion,reduced,positions:structuredClone(objectPositions),deleted:{...objectDeleted}}),reset:resetDocument,seek:seekMotion};
applyColors();document.body.classList.toggle('reduced',reduced);renderPopup();updateArtboard();buddyMotion('idle',true);
if(!storageOK)toast('Bản thử vẫn chạy. Dùng Xuất lựa chọn nếu trình duyệt chặn lưu.');
})();
