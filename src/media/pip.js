(() => {
  const candidates = [];
  function visit(doc) {
    if (!doc) return;
    candidates.push(...doc.querySelectorAll('video'));
    for (const f of doc.querySelectorAll('iframe,frame')) {
      try {visit(f.contentDocument)} catch {}
    }
  }
  visit(document);
  const open = candidates.find(v=>v.ownerDocument.pictureInPictureElement===v);
  if (open) { open.ownerDocument.exitPictureInPicture().catch(()=>{}); return; }
  const available = candidates.filter(v=>v.requestPictureInPicture && v.ownerDocument.pictureInPictureEnabled && !v.disablePictureInPicture && v.readyState);
  const area=v=>{const r=v.getBoundingClientRect();return r.width*r.height};
  available.sort((a,b)=>area(b)-area(a));
  const p = available.find(v=>!v.paused && !v.ended) || available[0];
  const prompt = () => {
    const hint=document.createElement('button');
    hint.textContent=p?'Click to open Picture-in-Picture':'Use Page actions → Picture in picture → Float this window';
    hint.style.cssText='position:fixed;right:20px;bottom:24px;z-index:2147483647;background:#1c2434;color:white;border:1px solid #7589ab;border-radius:9px;padding:12px;font:14px Segoe UI';
    hint.onclick=async()=>{try{if(p)await p.requestPictureInPicture();hint.remove()}catch{hint.textContent='Blocked. Try Float this window'}};
    document.documentElement.append(hint);
    setTimeout(()=>hint.remove(),6000);
  };
  if (p) p.requestPictureInPicture().catch(prompt);
  else prompt();
})();