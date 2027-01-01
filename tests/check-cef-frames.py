from pathlib import Path
import subprocess
root=Path('target/cef-check').resolve()
root.mkdir(exist_ok=True)
js=Path('crates/asi/src/cef/dom.js').read_text()
for external in ['true','false']:
 page="""<body><p>Main</p><iframe></iframe><iframe sandbox srcdoc="Blocked"></iframe><script>
 const f=document.querySelector('iframe');
 const d=f.contentDocument;
 d.body.innerHTML='<iframe></iframe>';
 const g=d.querySelector('iframe'),inner=g.contentDocument;
 inner.body.innerHTML='<p>Nested</p><div hidden>Hidden</div><textarea>Secret</textarea>';
 const search=document.createElement("input");
 search.placeholder="Search";
 search.value="Private value";
 document.body.prepend(search);
 const secret=document.createElement("input");
 secret.type="password";secret.placeholder="Private hint";document.body.prepend(secret);
 const area=inner.querySelector("textarea");
 area.placeholder="Enter code";
 const labels=Array.from({length:64},(_,i)=>{
 const label=document.createElement("span");label.textContent="Item"+i;
 label.style.cssText="position:fixed;left:2px;top:2px";
 document.body.append(label);return label;
 });
 let loaded=0,stale,removed=false;
 const messages=[];
 window.cef={trigger:(key,v)=>messages.push(JSON.parse(v))};
 function install(enabled){const cfg={epoch:1,external:EXTERNAL,bridge:'test',enabled};
 SCRIPT
 }
 install(true);
 const s=window[Symbol.for('samp.translator.dom.v1')];
 const seen=new Set();let repeats=0,painted=0;
 // The page can redraw a label faster than the first model response.
 let coldRequests=0,coldShown=false;
 setTimeout(()=>{
   const holder=inner.createElement('span');
   holder.style.cssText='position:fixed;left:2px;top:2px';
   inner.body.append(holder);
   holder.textContent='Refreshing';
   let changes=0;
   const refresh=setInterval(()=>{
    holder.textContent='Refreshing';
    if(++changes===14){
     clearInterval(refresh);
     setTimeout(()=>{coldShown=holder.textContent==='Translated';holder.remove()},400);
    }
   },25);
 },600);
 // Reveal through CSSOM, like an opacity transition, without a DOM mutation.
 // Both windows open between periodic sweeps.
 const sheet=document.createElement("style");
 sheet.textContent=".fade{opacity:0}";
 document.head.append(sheet);
 const fade=sheet.sheet.cssRules[0].style;
 let warmMs=-1,lateMs=-1,lateRequests=0,hiddenWrites=0,late;
 setTimeout(()=>{
   late=document.createElement("p");late.textContent="Delayed";
   document.body.append(late);
 },2130);
 setTimeout(()=>{
   const menu=document.createElement("div");
   menu.className="fade";menu.textContent="Nested";
   document.body.append(menu);
   const changed=menu.cloneNode(true);
   document.body.append(changed);
   setTimeout(()=>{changed.textContent="123"},20);
   setTimeout(()=>{
     if(menu.textContent!=="Nested"||late.textContent!=="Delayed")hiddenWrites++;
     const opened=performance.now();
     fade.opacity="1";
     const probe=setInterval(()=>{
       if(menu.textContent==="Translated"&&warmMs<0)warmMs=performance.now()-opened;
       if(late.textContent==="Translated"&&lateMs<0)lateMs=performance.now()-opened;
     },5);
     setTimeout(()=>{
       if(changed.textContent!=="123")hiddenWrites++;
       clearInterval(probe);menu.remove();late.remove();changed.remove();
     },700);
   },40);
 },2380);
 const timer=setInterval(()=>{
 if(s.mailboxBusy&&!removed&&performance.now()>1800&&s.mailbox.contentDocument.body.textContent.includes('Updated hint')){
  s.mailbox.remove();removed=true;return;
 }
 if(s.mailboxBusy&&!s.mailbox.isConnected)return;
 if(s.mailboxBusy){const raw=s.mailbox.contentDocument.body.textContent;messages.push(JSON.parse(raw));s.acknowledge(raw)}
 for(const m of messages.splice(0)){
 if(!m.nodes.length)s.apply({...m,handshake:true});
 for(const n of m.nodes){
  if(n.text==='Nested')repeats++;
  seen.add(n.text);
  if(n.text==='Delayed'){lateRequests++;late.className='fade';}
  if(n.text==='Refreshing'){
   coldRequests++;
   setTimeout(()=>s.apply({...m,...n,text:'Translated'}),420);
   continue;
  }
  if(n.text==='Enter code')stale={...m,...n,text:'Stale'};
  s.apply({...m,...n,text:'Translated'});
 }
 if(!loaded&&labels.every(el=>el.textContent==='Translated'))loaded=performance.now();
 }
 },100);
 for(const ms of [1250,1450,1650,2200,2700,3200])setTimeout(()=>{
   const label=inner.querySelector('p');
   if(ms%400===50)label.firstChild.data='Nested';
   else label.textContent='Nested';
   setTimeout(()=>{if(label.textContent==='Translated')painted++},8);
 },ms);
 setTimeout(()=>{inner.body.append('Dynamic');area.placeholder='Updated hint'},1800);
 setTimeout(()=>{if(stale)s.apply(stale)},3100);
 setTimeout(()=>{
 const ok=warmMs>=0&&warmMs<=80&&lateMs>=0&&lateMs<=80&&lateRequests===1&&hiddenWrites===0&&coldRequests===1&&coldShown&&repeats===1&&painted===6&&(EXTERNAL||removed)&&inner.querySelector('p').textContent==='Translated'&&document.querySelector('p').textContent==='Translated'&&inner.body.lastChild.data==='Translated'&&loaded>0&&loaded<1500&&search.value==='Private value'&&search.placeholder==='Translated'&&
 area.placeholder==='Translated'&&area.value==='Secret'&&secret.placeholder==='Private hint'&&
 seen.has('Updated hint')&&!seen.has('Secret')&&!seen.has('Private value')&&!seen.has('Private hint')&&seen.size===72&&s.frames.size===2;
 const old=inner.querySelector("p").firstChild,oldId=s.ids.get(old),entry=s.entries.get(oldId);
 f.remove();
 old.data=entry.source;entry.shown=null;s.answers.delete(entry.source);
 s.complete(oldId,entry.revision,"Stale",{doc:inner});
 const detached=!s.answers.has(entry.source);
 s.sweep();
 const clean=detached&&s.entries.size===66&&!s.waiting.size;
 install(false);
 document.body.innerText=ok&&clean&&search.placeholder==='Search'&&document.querySelector('p').textContent==='Main'?'PASS '+JSON.stringify({loaded,warmMs,lateMs}):'FAIL '+JSON.stringify([loaded,ok,clean,seen.size,repeats,painted,coldRequests,coldShown,warmMs,lateMs,lateRequests,hiddenWrites]);
 },3700);
 </script>""".replace('EXTERNAL',external).replace('SCRIPT',js.replace('__CEF_CONFIG__','cfg'))
 path=root/'index.html'
 path.write_text(page)
 out=subprocess.check_output([r'C:/Program Files/Google/Chrome/Application/chrome.exe','--headless','--disable-gpu','--no-first-run','--user-data-dir='+str(root/'profile'),'--virtual-time-budget=4400','--dump-dom',path.as_uri()],stderr=subprocess.DEVNULL,timeout=25)
 print('external=' + external, out.split(b'<body>')[-1].split(b'</body>')[0][:210].decode(errors='replace'))
 assert b'<body>PASS' in out
