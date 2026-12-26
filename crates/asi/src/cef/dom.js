(()=>{
 const config=__CEF_CONFIG__,key=Symbol.for("samp.translator.dom.v1");
 if(!document.body||!document.documentElement)return;
 const old=window[key];
 if(old&&old.epoch===config.epoch&&old.enabled===config.enabled)return;
 if(old)old.stop();
 if(!config.enabled){delete window[key];return;}
 const s={config,epoch:config.epoch,enabled:true,ready:false,stopped:false,returnReady:!config.external,
 doc:String(performance.timeOrigin)+"-"+Math.random().toString(36).slice(2),
 entries:new Map(),ids:new WeakMap(),queued:new Map(),serial:0,scheduled:false};
 s.stop=()=>{
  s.stopped=true;if(s.observer)s.observer.disconnect();clearInterval(s.timer);
  for(const e of s.entries.values())if(e.node.isConnected&&e.shown!==null&&e.node.data===e.shown)e.node.data=e.source;
  s.entries.clear();s.queued.clear();if(s.mailbox)s.mailbox.remove();
 };
 window[key]=s;
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
s.visible=node=>{
 const p=node.parentElement;
 if(!node.isConnected||!p||p.closest("input,textarea,select,script,style,noscript,[contenteditable]"))return false;
 if(!p.checkVisibility({opacityProperty:true,visibilityProperty:true}))return false;
 const r=document.createRange();r.selectNodeContents(node);
 return [...r.getClientRects()].some(b=>b.width>0&&b.height>0&&b.right>0&&b.bottom>0&&b.left<innerWidth&&b.top<innerHeight);
};
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
s.publish=payload=>{
 if(s.config.external){cef.trigger("SAMPTranslatorBridgeV1",payload);return;}
 if(s.mailboxBusy)throw Error("Pending mailbox delivery");
 if(!s.mailbox){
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
 catch(error){
  // TODO(SAMP-38): Remove temporary return-channel diagnostics.
  if(!s.returnReported){s.returnReported=true;console.error("SAMP_TRANSLATOR_CEF_RETURN_FAILED");}
 }
 s.scheduled=true;setTimeout(s.emit,1000);return false;
};
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
s.emit=()=>{
 s.scheduled=false;if(s.stopped)return;
 if(!s.checkReturn())return;
 const values=[...s.queued.values()].slice(0,8);if(!values.length)return;
 for(const n of values){s.queued.delete(n.id);const e=s.entries.get(n.id);if(e)e.sent=performance.now();}
 try{s.publish(JSON.stringify({version:1,epoch:s.epoch,document:s.doc,nodes:values}));}
 catch(error){for(const n of values)s.queued.set(n.id,n);s.scheduled=true;setTimeout(s.emit,1000);return;}
 if(s.queued.size){s.scheduled=true;setTimeout(s.emit,50);}
};
s.schedule=()=>{if(!s.scheduled){s.scheduled=true;setTimeout(s.emit,50);}};
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
s.enqueue=node=>{
 if(s.stopped||node.nodeType!==Node.TEXT_NODE)return;
 const text=node.data;let id=s.ids.get(node),e=s.entries.get(id);
 if(e&&(text===e.shown||text===e.source))return;
 if(!text.trim()||text.length>2048||!/[\p{L}]/u.test(text)||!s.visible(node))return;
 if(!e){
  if(s.entries.size>=4096)return;
  id=++s.serial;s.ids.set(node,id);e={node,source:text,revision:0,shown:null};s.entries.set(id,e);
 }
 e.source=text;e.shown=null;e.revision++;
 s.queued.set(id,{id,revision:e.revision,text});s.schedule();
};
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
s.roots=[];s.scanning=false;
s.scan=root=>{
 if(s.stopped)return;
 if(root.nodeType===Node.TEXT_NODE){s.enqueue(root);return;}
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
s.sweep=()=>{
 for(const [id,e]of s.entries){
  if(!e.node.isConnected){s.entries.delete(id);s.queued.delete(id);continue;}
  if(e.shown===null&&e.node.data===e.source&&performance.now()-(e.sent||0)>5000&&s.visible(e.node)){
   s.queued.set(id,{id,revision:e.revision,text:e.source});s.schedule();
  }
 }
 if(!s.scanning)s.scan(document.body);
};
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
s.apply=message=>{
 if(s.stopped||message.document!==s.doc||message.epoch!==s.epoch)return;
 if(message.handshake){s.returnReady=true;s.schedule();return;}
 const e=s.entries.get(message.id);
 if(!e||e.revision!==message.revision||!s.visible(e.node)||e.node.data!==e.source)return;
 e.shown=message.text;e.node.data=message.text;
};
s.acknowledge=payload=>{
 if(s.mailbox&&s.mailbox.contentDocument.body.textContent===payload){
  s.mailbox.contentDocument.body.textContent="";s.mailboxBusy=false;
 }
};
})();
// @stage
(()=>{const s=window[Symbol.for('samp.translator.dom.v1')];if(!s||s.ready)return;
if(!s.scan||!s.enqueue||!s.apply||!s.sweep||!s.emit||!s.publish||!s.visible)return;
s.observer=new MutationObserver(records=>{
 for(const record of records){
  if(record.type==="characterData")s.enqueue(record.target);
  else if(record.type==="childList")for(const node of record.addedNodes)s.scan(node);
  else s.scan(record.target);
 }
});
s.observer.observe(document.documentElement,{subtree:true,characterData:true,childList:true,attributes:true,attributeFilter:["class","style","hidden"]});
// TODO(SAMP-38): Remove temporary installation diagnostics.
console.error("SAMP_TRANSLATOR_CEF_READY");
s.ready=true;s.timer=setInterval(s.sweep,1000);s.sweep();
})();
