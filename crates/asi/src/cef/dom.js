(()=>{
 const config=__CEF_CONFIG__,key=Symbol.for("samp.translator.dom.v1");
 if(!document.body||!document.documentElement)return;
 const old=window[key];
 if(old?.epoch===config.epoch&&old.enabled===config.enabled&&old.config.collectOnly===config.collectOnly)return;
 old?.stop();
 if(!config.enabled){delete window[key];return;}
 const s={config,epoch:config.epoch,enabled:true,returnReady:!config.external,
 doc:String(performance.timeOrigin)+"-"+Math.random().toString(36).slice(2),
 entries:new Map(),ids:new WeakMap(),queued:new Map(),serial:0};
 s.stop=()=>{
  s.stopped=true;s.observer?.disconnect();clearInterval(s.timer);clearTimeout(s.wake);
  for(const e of s.entries.values())if(e.node.isConnected&&e.shown!==null&&s.read(e.node)===e.shown)s.write(e.node,e.source);
  s.entries.clear();s.queued.clear();s.mailbox?.remove();s.waiting?.clear();
 };
 window[key]=s;
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
s.frames=new Map();
s.live=(d,visible=true)=>{
 while(d!==document){
  const f=s.frames.get(d);
  if(!f?.isConnected||f.contentDocument!==d)return false;
  if(visible){
   if(!f.checkVisibility({opacityProperty:true,visibilityProperty:true}))return false;
   const r=f.getBoundingClientRect(),w=f.ownerDocument.defaultView;
   if(!w||!r.width||!r.height||r.right<=0||r.bottom<=0||r.left>=w.innerWidth||r.top>=w.innerHeight)return false;
  }
  d=f.ownerDocument;
 }
 return true;
};
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
s.hint=n=>n.nodeType===1&&n.matches("input[placeholder],textarea[placeholder]")&&
 ["text","search","email","url","tel","number","textarea"].includes(n.type)&&
 !n.closest("[contenteditable],[autocomplete~=current-password],[autocomplete~=new-password],[autocomplete~=one-time-code]");
s.read=n=>n.nodeType===3?n.data:s.hint(n)?n.getAttribute("placeholder"):null;
s.write=(n,t)=>{
 if(n.nodeType===3)n.data=t;
 else if(s.hint(n))n.setAttribute("placeholder",t);
};
s.hints=root=>{
 if(s.hint(root))s.enqueue(root);
 if(root.querySelectorAll)for(const el of root.querySelectorAll("input[placeholder],textarea[placeholder]"))s.enqueue(el);
};
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
s.visible=node=>{
 const d=node.ownerDocument,w=d.defaultView;
 if(!w||!s.live(d))return false;
 if(s.hint(node)){
  const b=node.getBoundingClientRect();
  return node.isConnected&&node.checkVisibility({opacityProperty:true,visibilityProperty:true})&&b.width>0&&b.height>0&&b.right>0&&b.bottom>0&&b.left<w.innerWidth&&b.top<w.innerHeight;
 }
 const p=node.parentElement;
 if(!node.isConnected||!p||p.closest("input,textarea,select,script,style,noscript,[contenteditable]"))return false;
 if(!p.checkVisibility({opacityProperty:true,visibilityProperty:true}))return false;
 const r=d.createRange();r.selectNodeContents(node);
 return [...r.getClientRects()].some(b=>b.width>0&&b.height>0&&b.right>0&&b.bottom>0&&b.left<w.innerWidth&&b.top<w.innerHeight);
};
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
s.publish=payload=>{
 if(s.config.external){cef.trigger("SAMPTranslatorBridgeV1",payload);return;}
 if(s.mailboxBusy)throw Error("Pending mailbox delivery");
 if(!s.mailbox?.isConnected){
  const box=document.createElement("iframe");box.name=s.config.bridge;
  box.tabIndex=-1;box.ariaHidden="true";
  box.style.cssText="position:fixed;left:-10000px;top:-10000px;width:1px;height:1px;pointer-events:none;border:0";
  document.body.append(box);s.mailbox=box;
 }
 s.mailbox.contentDocument.body.textContent=payload;s.mailboxBusy=true;
};
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
s.checkReturn=()=>{
 if(s.returnReady)return true;
 try{s.publish(JSON.stringify({version:1,epoch:s.epoch,document:s.doc,nodes:[]}));}
 catch{ /* Retry below while the external bridge starts. */ }
 s.retry=setTimeout(s.schedule,1000);return false;
};
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
// Keep only exact final answers in this document and translation epoch.
// A framework may reset the same text node or mount a new one each tick.
s.answers=new Map();
s.remember=(source,answer)=>{
 if(source.length+answer.length>2048)return;
 s.answers.delete(source);
 if(s.answers.size>=256)s.answers.delete(s.answers.keys().next().value);
 s.answers.set(source,answer);
};
s.present=e=>{
 if(e.shown===e.source)return;
 if(!s.visible(e.node)){s.defer(e.node);return;}
 s.waiting.delete(e.node);s.tried.delete(e.node);
 // Bound observer feedback if the page immediately undoes every write.
 const now=performance.now();
 if(!s.until||now>=s.until){s.until=now+16;s.writes=0;}
 if(++s.writes<=128)s.write(e.node,e.shown);
};
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
// CSS transitions can reveal a cached label without another mutation.
// Retry briefly, then leave persistently hidden nodes to the normal sweep.
s.waiting=new Map();s.tried=new WeakSet();
s.defer=n=>{
 if(!n.isConnected||s.tried.has(n)||s.waiting.size>=128)return;
 s.tried.add(n);s.waiting.set(n,0);
 if(!s.wake)s.wake=setTimeout(s.reveal,16);
};
s.reveal=()=>{
 if(s.stopped)return;
 let delay=64;
 for(const [n,age] of s.waiting){
  if(!n.isConnected){s.waiting.delete(n);s.tried.delete(n);}
  else if(s.visible(n)){
   s.waiting.delete(n);s.tried.delete(n);s.enqueue(n);
  }else if(age>=15)s.waiting.delete(n);
  else{if(age<7)delay=16;s.waiting.set(n,age+1);}
 }
 s.wake=s.waiting.size?setTimeout(s.reveal,delay):0;
};
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
// Keep a request alive across remounts. Only current revisions in the
// originating frame may participate, even when the first node is gone.
s.pending=new Map();
s.join=(id,e)=>{
 const p=s.pending.get(e.source);
 if(!p||p.doc!==e.node.ownerDocument||performance.now()-p.sent>=5000||p.targets.size>=4096)return false;
 p.targets.set(id,e.revision);e.sent=p.sent;
 return true;
};
s.reserve=(n,e)=>{
 if(s.pending.size>=256||s.pending.has(n.text))return;
 s.pending.set(n.text,{id:n.id,revision:n.revision,doc:e.node.ownerDocument,
  sent:performance.now(),targets:new Map([[n.id,n.revision]])});
};
s.expire=()=>{
 for(const [text,p] of s.pending){
  if(performance.now()-p.sent>=5000||(p.doc!==document&&!s.frames.has(p.doc)))s.pending.delete(text);
 }
};
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
s.complete=(id,revision,answer,request)=>{
 const e=s.entries.get(id);
 if(!e||e.revision!==revision||e.shown!==null||s.read(e.node)!==e.source)return;
 if(request&&request.doc!==e.node.ownerDocument)return;
 if(!e.node.isConnected||!s.live(e.node.ownerDocument,false))return;
 s.remember(e.source,answer);s.queued.delete(id);e.shown=answer;s.present(e);
};
s.finish=message=>{
 for(const [text,p] of s.pending){
  if(p.id!==message.id||p.revision!==message.revision)continue;
  s.pending.delete(text);
  for(const [id,rev] of p.targets)s.complete(id,rev,message.text,p);
  return;
 }
 s.complete(message.id,message.revision,message.text);
};
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
s.batch=()=>{
 const values=[];let size=0;
 for(const [id,n] of s.queued){
  const e=s.entries.get(id);
  if(!e||!s.visible(e.node)||s.read(e.node)!==n.text){s.queued.delete(id);continue;}
  if(s.join(id,e)){s.queued.delete(id);continue;}
  size+=JSON.stringify(n).length*3;
  if(values.length&&size>31000)break;
  if(!s.config.collectOnly)s.reserve(n,e);values.push(n);
  if(values.length===(s.config.external?8:32))break;
 }
 return values;
};
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
s.emit=()=>{
 s.scheduled=false;if(s.stopped)return;
 if(s.mailboxBusy||!s.checkReturn())return;
 const values=s.batch();if(!values.length)return;
 for(const n of values){s.queued.delete(n.id);const e=s.entries.get(n.id);if(e)e.sent=performance.now();}
 try{s.publish(JSON.stringify({version:1,epoch:s.epoch,document:s.doc,nodes:values}));}
 catch(error){for(const n of values){s.pending.delete(n.text);s.queued.set(n.id,n);}s.scheduled=true;setTimeout(s.emit,1000);return;}
 if(!s.mailboxBusy&&s.queued.size)s.schedule();
};
s.schedule=()=>{if(!s.scheduled){s.scheduled=true;setTimeout(s.emit,16);}};
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
s.enqueue=node=>{
 if(s.stopped||(node.nodeType!==3&&!s.hint(node)))return;
 const text=s.read(node);let id=s.ids.get(node),e=s.entries.get(id);
 if(s.config.collectOnly===1&&!text.includes("/"))return;
 if(e&&text===e.shown)return;
 if(e&&text===e.source){
  if(e.shown!==null)s.present(e);
  else if(s.answers.has(text))s.complete(id,e.revision,s.answers.get(text));
  return;
 }
 if(!text.trim()||text.length>2048||!/[\p{L}]/u.test(text))return;
 if(!s.visible(node)){if(s.answers.has(text))s.defer(node);return;}
 if(!e){
  if(s.entries.size>=4096)return;
  id=++s.serial;s.ids.set(node,id);e={node,source:text,revision:0,shown:null};s.entries.set(id,e);
 }
 e.source=text;e.shown=null;e.revision++;
 if(s.answers.has(text)){
  s.queued.delete(id);e.shown=s.answers.get(text);s.present(e);return;
 }
 if(s.join(id,e)){s.queued.delete(id);return;}
 s.queued.set(id,{id,revision:e.revision,text});s.schedule();
};
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
s.roots=[];s.scanning=false;
s.scan=root=>{
 if(s.stopped)return;
 if(root.nodeType===Node.TEXT_NODE){s.enqueue(root);return;}
 if(root.localName==="iframe"&&root!==s.mailbox&&!s.refresh){
  s.refresh=setTimeout(()=>{s.refresh=null;s.sweep();},50);
 }
 s.hints(root);
 if(root.childNodes.length===1&&root.firstChild.nodeType===3){s.enqueue(root.firstChild);return;}
 if(s.roots.length<32)s.roots.push(document.createTreeWalker(root,NodeFilter.SHOW_TEXT));
 if(!s.scanning){s.scanning=true;setTimeout(s.scanStep,0);}
};
s.scanStep=()=>{
 if(s.stopped)return;
 for(let count=0;count<64&&s.roots.length;count++){
  const walker=s.roots[0],node=walker.nextNode();
  if(node)s.enqueue(node);else s.roots.shift();
 }
 if(s.roots.length)setTimeout(s.scanStep,0);else s.scanning=false;
};
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
s.discover=()=>{
 const docs=[document],next=new Map();
 for(const d of docs){
  for(const f of d.querySelectorAll("iframe,frame")){
   if(f===s.mailbox)continue;
   const child=f.contentDocument;
   if(!child||docs.length>=32)continue;
   if(child.documentElement){docs.push(child);next.set(child,f);}
  }
 }
 s.frames=next;
 s.observer.disconnect();
 for(const d of docs)s.watch(d);
 return docs;
};
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
s.sweep=()=>{
 if(s.stopped)return;
 if(s.mailbox&&!s.mailbox.isConnected){
  s.mailbox=null;s.mailboxBusy=false;s.pending.clear();
  for(const e of s.entries.values())if(e.shown===null)e.sent=-5001;
  if(s.queued.size)s.schedule();
 }
 const docs=s.discover();s.expire();
 for(const [id,e]of s.entries){
  if(!e.node.isConnected||(e.node.ownerDocument!==document&&!s.frames.has(e.node.ownerDocument))){s.ids.delete(e.node);s.entries.delete(id);s.queued.delete(id);continue;}
  if(e.shown===null&&s.read(e.node)===e.source&&performance.now()-(e.sent||0)>5000&&s.visible(e.node)){
   s.queued.set(id,{id,revision:e.revision,text:e.source});s.schedule();
  }
 }
 if(!s.scanning)for(const d of docs)if(d.body)s.scan(d.body);
};
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
s.apply=message=>{
 if(s.stopped||message.document!==s.doc||message.epoch!==s.epoch)return;
 if(message.handshake){clearTimeout(s.retry);s.returnReady=true;s.schedule();return;}
 s.finish(message);
};
s.acknowledge=payload=>{
 if(s.mailbox?.contentDocument?.body?.textContent===payload){
  s.mailbox.contentDocument.body.textContent="";s.mailboxBusy=false;if(s.queued.size)s.schedule();
 }
};
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
if(!s.defer||!s.pending||!s.finish||!s.batch||!s.hints||!s.checkReturn||!s.schedule||!s.apply||!s.live||!s.frames||!s.present||!s.discover||!s.scan||!s.enqueue||!s.sweep||!s.emit||!s.publish||!s.visible)return;
s.observer=new MutationObserver(records=>{
 for(const record of records){
  if(record.type==="characterData")s.enqueue(record.target);
  else if(record.type==="childList")for(const node of record.addedNodes)s.scan(node);
  else s.scan(record.target);
 }
});
s.watch=d=>s.observer.observe(d.documentElement,{subtree:true,characterData:true,childList:true,attributes:true,attributeFilter:["class","style","hidden","placeholder","type","autocomplete"]});

s.ready=true;s.timer=setInterval(s.sweep,1000);s.sweep();
})();
