(() => {
  // This panel owns only page media. It has no browser privileges.
  const id = 'nexora-media-panel';
  const previous = document.getElementById(id);
  if (previous?.shadowRoot?.getElementById('players')) { previous.shadowRoot.getElementById("close")?.click(); return; }
  const host = document.createElement('div');
  host.id = id;
  host.style.cssText = 'all:initial;position:fixed;right:16px;top:16px;z-index:2147483647';
  const root = host.attachShadow({mode:'open'});
  root.innerHTML = `<style>
    section{background:#191a1f;color:#f3f3f6;font:14px/1.5 "Segoe UI",sans-serif;
      width:min(340px,85vw);max-height:80vh;overflow:auto;border:1px solid #44454e;border-radius:12px;
      padding:16px;box-shadow:0 8px 30px #0006;color-scheme:dark}
    header,nav,label{display:flex;gap:6px;align-items:center;justify-content:space-between}
    button,select{border:1px solid #44464e;background:#25272e;color:inherit;font:inherit;border-radius:6px;padding:5px 8px}
    button:hover{background:#3a3d45}button:disabled{opacity:.5}select{width:100%;margin:12px 0 6px}
    label{margin:12px 0}input{accent-color:#ed3755;min-width:60px;flex:1}
    p,output{color:#c8cad2;font-size:12px}p{margin:6px 0 12px}nav{flex-wrap:wrap}
  </style><section role="dialog" aria-label="Media center">
    <header><b>Media center</b><button id="close" aria-label="Close media center">Close</button></header>
    <select id="players" aria-label="Player"></select>
    <p id="quality"></p>
    <nav><button id="back">−10s</button><button id="toggle">Play</button><button id="next">+10s</button>
      <button id="pip">Picture in picture</button></nav>
    <label><span>Auto PiP when leaving this tab</span><input style="min-width:auto;flex:none" type="checkbox" id="autoPip"></label>
    <p id="pipNotice"></p>
    <label>Tab volume <input id="volume" type="range" min="0" max="100" value="100"><span id="level">—</span></label>
    <button id="resetVolume">Restore site volume</button>
    <output id="status" role="status"></output><p id="scope"></p>
  </section>`;
  const $ = key => root.getElementById(key);
  let players = [], current, timer, limit=window.__nexoraMix?.level;
  const state = window.__nexoraPlayerTools ||= {};
  const canFloat = p => !!(p?.requestPictureInPicture && p.ownerDocument.pictureInPictureEnabled && !p.disablePictureInPicture);
  function autoPip(p) {
    state.stopAuto?.();
    if (!canFloat(p)) return;
    const doc = p.ownerDocument;
    let opened = false, pending = false, live = true;
    async function visibility() {
      if (!doc.hidden || !live) {
        if (opened && doc.pictureInPictureElement === p) {
          opened = false;
          try { await doc.exitPictureInPicture(); } catch {}
        }
        return;
      }
      if (pending || p.paused || p.ended || !p.isConnected || doc.pictureInPictureElement || doc.fullscreenElement) return;
      pending = true;
      try {
        await p.requestPictureInPicture();
        opened = true;
        state.pipNotice = '';
        if (!live || !doc.hidden) await visibility();
      } catch {
        state.pipNotice = 'Automatic PiP was blocked. Use the PiP button on this page.';
      } finally { pending = false; }
    }
    function left() { opened = false; }
    state.autoPlayer = p;
    state.stopAuto = () => {
      live = false;
      doc.removeEventListener('visibilitychange', visibility);
      p.removeEventListener('leavepictureinpicture', left);
      state.autoPlayer = state.stopAuto = null;
      state.pipNotice = '';
      visibility();
    };
    doc.addEventListener('visibilitychange', visibility);
    p.addEventListener('leavepictureinpicture', left);
  }
  $('autoPip').onchange = () => {
    if ($('autoPip').checked) autoPip(current);
    else state.stopAuto?.();
    scan();
  };
  const prior = document.activeElement;
  function scan() {
    if (!host.isConnected) { clearInterval(timer); return; }
    let inaccessible=false;
    const next=[];
    function visit(doc) {
      if(!doc){inaccessible=true;return}
      next.push(...doc.querySelectorAll('audio,video'));
      for (const f of doc.querySelectorAll('iframe,frame')){
        try{visit(f.contentDocument)}catch(_){inaccessible=true}
      }
    }
    visit(document);
    if (next.length!==players.length || next.some((v,i)=>v!==players[i])) {
      if(limit!==undefined) for(const p of next) if(!players.includes(p)){if(window.__nexoraMix)window.__nexoraMix.apply(p);else p.volume=limit;}
      players=next;
      if(!players.includes(current))current=players.find(p=>!p.paused)||players[0];
      $('players').textContent='';
      players.forEach((p,i)=>{
        const opt=document.createElement('option');
        opt.textContent=(p.localName==='video'?'Video ':'Audio ')+(i+1)+(p.title?' · '+p.title.slice(0,48):'');
        $('players').appendChild(opt);
      });
      $('players').selectedIndex=players.indexOf(current);
    }
    $('resetVolume').disabled=!window.__nexoraMix || limit==null;
    $('scope').textContent=inaccessible?'Use the embedded player for cross-origin frames.':'Volume applies to accessible players in this tab.';
    for(const key of ['toggle','back','next','volume','players']) $(key).disabled=!current;
    $('pip').disabled=!current?.requestPictureInPicture || !current.ownerDocument.pictureInPictureEnabled || !!current.disablePictureInPicture;
    if(state.autoPlayer && !state.autoPlayer.isConnected)state.stopAuto?.();
    $('pip').textContent=current && current.ownerDocument.pictureInPictureElement===current?'Exit PiP':'Picture-in-Picture';
    $('autoPip').disabled=!canFloat(current);
    $('autoPip').checked=!!current && state.autoPlayer===current;
    $('pipNotice').textContent=state.pipNotice || (state.autoPlayer?'Automatic for the selected video until it is replaced or you navigate.':'');
    if($('pip').disabled)$('scope').textContent+=' Picture in picture is unavailable for this player or engine.';
    if(!current){$('quality').textContent='No accessible media on this page.';return}
    const q=current.getVideoPlaybackQuality?.();
    $('quality').textContent=(current.videoHeight?current.videoWidth+' × '+current.videoHeight:'Audio or loading')+
      ' · '+Math.floor(current.currentTime)+'s · '+(q?q.droppedVideoFrames+' dropped / '+q.totalVideoFrames+' frames':'Frame counts unavailable');
    $('toggle').textContent=current.paused?'Play':'Pause';
    const vol=Math.round((limit??current.volume)*100);
    $('volume').value=vol;$('level').textContent=vol+'%';
  }
  $('players').onchange=()=>{current=players[$('players').selectedIndex];scan()};
  $('volume').oninput=()=>{limit=Number($('volume').value)/100;
    if(window.__nexoraMix) window.__nexoraMix.set(limit);
    else for(const p of players)p.volume=limit;
    scan();
  };
  $('resetVolume').onclick=()=>{limit=undefined;window.__nexoraMix.set();scan()};
  for(const cmd of ['back','next','toggle','pip']) $(cmd).onclick=async()=>{
    const p=current;
    if(!p?.isConnected){scan();return}
    $('status').textContent='';
    try{
      if(cmd==='toggle'){if(p.paused)await p.play();else p.pause()}
      else if(cmd==='pip'){
        if(p.ownerDocument.pictureInPictureElement===p) await p.ownerDocument.exitPictureInPicture();
        else await p.requestPictureInPicture();
      }else{
        if(!p.seekable.length)throw Error('Unavailable');
        p.currentTime=Math.max(p.seekable.start(0),Math.min(p.seekable.end(p.seekable.length-1),p.currentTime+(cmd==='back'?-10:10)));
      }
    }catch(_){$('status').textContent='This action was unavailable. Try the player’s own controls.'}
    scan();
  };
  $('close').onclick=()=>{clearInterval(timer);host.remove();prior?.focus?.({preventScroll:true})};
  root.addEventListener('keydown',e=>{e.stopPropagation();if(e.key==='Escape')$('close').click()});
  document.documentElement.appendChild(host);
  scan();timer=setInterval(scan,1000);$('close').focus();
})();