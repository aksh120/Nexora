(() => {
  const old=document.getElementById('nx-reader');
  if(old?.shadowRoot?.querySelector('#exit')){old.shadowRoot.querySelector('#exit').click();return}
  const article=document.querySelector('article')||document.querySelector('main,[role=main]')||document.body;
  const blocks=Array.from(article.querySelectorAll('h1,h2,h3,h4,p,li,pre,blockquote')).filter(b=>
    b.getClientRects().length && !b.closest('header nav,nav,footer,aside,form,[hidden],[aria-hidden=true]') &&
    !b.parentElement.closest('li,blockquote,pre'));
  const host=document.createElement('dialog');
  host.id='nx-reader';
  host.setAttribute('aria-label','Nexora reader');
  host.style.cssText='position:fixed;inset:0;width:100%;height:100%;max-width:none;max-height:none;z-index:2147483647;padding:0;border:0;overflow:auto;margin:0;background:#17181a;color:#eee;overscroll-behavior:contain';
  const root=host.attachShadow({mode:'open'});
  root.innerHTML=`<style>
    nav{position:sticky;top:0;display:flex;flex-wrap:wrap;justify-content:center;align-items:center;gap:12px;background:inherit;background-color:var(--paper,#17181a);padding:12px;border-bottom:1px solid #8886}
    button,select{padding:7px 12px;border:1px solid #8888;background:transparent;color:inherit;border-radius:6px;font:15px system-ui}
    :focus-visible{outline:3px solid currentColor;outline-offset:3px}
    option{background:Canvas;color:CanvasText}
    article{font:21px/1.7 Georgia,serif;max-width:66ch;margin:3rem auto;padding:0 5vw 20vh;overflow-wrap:anywhere}
    h1,h2,h3,h4{line-height:1.25}pre{white-space:pre-wrap}small{font:14px system-ui}
    </style>
    <nav><button id="exit">Close reader</button><button aria-label="Smaller text" id="less">A−</button><button aria-label="Larger text" id="more">A+</button>
    <select aria-label="Paper"><option>Dark</option><option>Light</option><option>Sepia</option></select>
    <button id="width">Wide</button><button id="font">Sans serif</button></nav><article><small></small></article>`;
  const find=s=>root.querySelector(s), body=find('article');
  const append=(tag,text)=>{const b=document.createElement(tag);b.textContent=text;body.append(b)};
  if(!blocks.some(b=>b.localName==='h1'))append('h1',document.title);
  let count=0;
  for(const b of blocks){
    const text=b.innerText.trim();
    if(!text)continue;
    append(b.localName==='li'?'p':b.localName,b.localName==='li'?'• '+text:text);
    count+=text.length;
    if(count>1000000){append('p','Long article truncated. Close reader to continue on the page.');break}
  }
  if(!count)append('p',article.innerText.slice(0,1000000)||'No article text found.');
  find('small').textContent=location.hostname+' · '+Math.ceil(body.textContent.split(/\s+/).length/220)+' min read';
  let size=21,wide=false,sans=false;
  const before=document.activeElement;
  const close=()=>{if(host.open)host.close();host.remove();before?.focus?.({preventScroll:true})};
  find('#exit').onclick=close;
  host.oncancel=close;
  host.addEventListener('keydown',e=>{if(e.key==='Escape')close()});
  find('#more').onclick=()=>body.style.fontSize=(size=Math.min(38,size+2))+'px';
  find('#less').onclick=()=>body.style.fontSize=(size=Math.max(15,size-2))+'px';
  find('#width').onclick=e=>{wide=!wide;body.style.maxWidth=wide?'88ch':'66ch';e.target.textContent=wide?'Narrow':'Wide'};
  find('#font').onclick=e=>{sans=!sans;body.style.fontFamily=sans?'system-ui':'Georgia,serif';e.target.textContent=sans?'Serif':'Sans serif'};
  find('select').onchange=e=>{
    const [bg,fg]=[['#17181a','#eee'],['#fafafa','#191919'],['#f7eed9','#433723']][e.target.selectedIndex];
    host.style.background=bg;host.style.color=fg;host.style.setProperty('--paper',bg);
  };
  document.documentElement.append(host);
  if(host.showModal)host.showModal();else host.style.display='block';
  find('#exit').focus();
})();