(() => {
  const prior=document.activeElement;
  const old=document.getElementById('nx-annotations');
  if(old?.shadowRoot?.getElementById('done')){old.shadowRoot.getElementById('done').click();return}
  const host=document.createElement('aside');
  host.id='nx-annotations';
  host.style.cssText='all:initial;position:fixed;right:16px;bottom:20px;z-index:2147483647';
  const root=host.attachShadow({mode:'open'});
  root.innerHTML=`<style>
    section{font:14px/1.45 system-ui;color:#fafafa;background:#191a1f;border:1px solid #555;border-radius:12px;padding:14px;width:min(330px,80vw);max-height:70vh;overflow:auto;box-shadow:0 8px 28px #1116}
    p{color:#c3c4ce;margin:6px 0 12px}
    nav{display:flex;gap:6px;flex-wrap:wrap;align-items:center}
    input,button,select{background:#2d3039;border:1px solid #555;color:inherit;border-radius:6px;padding:7px;font:inherit}
    input{display:block;box-sizing:border-box;width:100%;margin-bottom:8px}
    ol{padding:0;list-style:none}li{display:flex;gap:6px;margin:6px 0}li button:first-child{flex:1;text-align:left;overflow-wrap:anywhere}
    :focus-visible{outline:2px solid #ffa9b6}
    </style><section aria-label="Annotations"><b>Page highlights</b>
    <p>Select text in one paragraph, then highlight it. Marks and comments are visible to this site and disappear on reload.</p>
    <input id="comment" aria-label="Comment" placeholder="Optional comment" maxlength="200">
    <nav><select id="tone" aria-label="Highlight color"><option value="#ffe689">Yellow</option><option value="#a0efd5">Mint</option><option value="#ffc1dc">Pink</option></select>
    <button id="mark">Highlight</button><button id="done">Close</button></nav>
    <output role="status"></output><ol></ol></section>`;
  const find=s=>root.querySelector(s);
  let range;
  const save=()=>{
    const sel=getSelection();
    if(!sel?.rangeCount||sel.isCollapsed||host.contains(sel.anchorNode))return;
    const r=sel.getRangeAt(0);
    if(r.startContainer===r.endContainer && r.startContainer.nodeType===3 && !r.startContainer.parentElement?.closest('mark,input,textarea,[contenteditable]'))range=r.cloneRange();
    else range=null;
  };
  save();
  document.addEventListener('selectionchange',save);
  const render=()=>{
    const list=find('ol');list.textContent='';
    for(const m of Array.from(document.querySelectorAll('mark[data-nx-highlight]')).slice(0,100)){
      const row=document.createElement('li'),jump=document.createElement('button'),remove=document.createElement('button');
      jump.textContent=(m.textContent||'').slice(0,64)+(m.title?' · '+m.title.slice(0,200):'');
      jump.onclick=()=>m.scrollIntoView({block:'center'});
      remove.textContent='Remove';remove.onclick=()=>{m.replaceWith(document.createTextNode(m.textContent));render()};
      row.append(jump,remove);list.append(row);
    }
  };
  find('#mark').onclick=()=>{
    try{
      if(!range||range.collapsed||!range.startContainer.isConnected||range.startContainer!==range.endContainer||range.toString().length>3000)throw Error();
      const m=document.createElement('mark');m.dataset.nxHighlight='';
      m.style.cssText='color:#151515;background:'+find('#tone').value;
      m.title=find('#comment').value;
      range.surroundContents(m);range=null;
      getSelection().removeAllRanges();find('#comment').value='';find('output').textContent='';render();
    }catch{find('output').textContent='Select a shorter passage without crossing formatting boundaries.'}
  };
  find('#done').onclick=()=>{document.removeEventListener('selectionchange',save);host.remove();prior?.focus?.({preventScroll:true})};
  root.addEventListener('keydown',e=>{e.stopPropagation();if(e.key==='Escape')find('#done').click()});
  document.documentElement.appendChild(host);render();find('#comment').focus();
})();