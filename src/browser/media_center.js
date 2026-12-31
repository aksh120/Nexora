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
    header{position:sticky;top:-16px;background:#191a1f;padding:8px 0;z-index:1}
    details{border-top:1px solid #393a42;margin-top:10px;padding-top:8px}
    summary{cursor:pointer;font-weight:600;padding:4px 0}
    output{display:block;margin-top:6px}
    :focus-visible{outline:2px solid #ff8096;outline-offset:2px}
    header,nav,label{display:flex;gap:6px;align-items:center;justify-content:space-between}
    button,select{border:1px solid #44464e;background:#25272e;color:inherit;font:inherit;border-radius:6px;padding:5px 8px}
    button:hover{background:#3a3d45}button:disabled{opacity:.5}select{width:100%;margin:12px 0 6px}
    label{margin:12px 0}input{accent-color:#ed3755;min-width:60px;flex:1}
    p,output{color:#c8cad2;font-size:12px}p{margin:6px 0 12px}nav{flex-wrap:wrap}
  </style><section role="dialog" aria-label="Media center">
    <header><b>Media center</b><button id="close" aria-label="Close media center">Close</button></header>
    <select id="players" aria-label="Player"></select>
    <p id="quality"></p><output id="health" role="status"></output>
    <label>Remember on this site<input type="checkbox" id="remember"></label>
    <button id="resumeHere" hidden>Resume saved position</button><details><summary>Decode capabilities</summary>
    <button id="decode">Check decoding</button><output id="decodeStatus" role="status"></output></details>
    <nav><button id="back">−10s</button><button id="toggle">Play</button><button id="next">+10s</button>
      <button id="pip">Picture in picture</button></nav>
    <label><span>Auto PiP when leaving this tab</span><input style="min-width:auto;flex:none" type="checkbox" id="autoPip"></label>
    <p id="pipNotice"></p>
    <details id="frameTools" hidden><summary>Embedded players</summary>
      <select id="frameList" aria-label="Embedded frame"></select>
      <nav><button id="focusFrame">Focus frame</button><button id="expandFrame">Expand frame</button></nav>
    </details>
    <label>Tab volume <input id="volume" type="range" min="0" max="100" value="100"><span id="level">—</span></label>
    <label>Seek <input id="seek" type="range" min="0" step="0.1"><span id="duration"></span></label>
    <nav><button id="mute">Mute</button><button id="loop">Loop off</button>
      <select id="speed" style="width:auto;margin:0" aria-label="Speed"></select></nav>
    <nav style="margin-top:8px"><button id="cinema">Cinema</button>
      <button id="full">Fullscreen</button><button id="capture">Save frame</button></nav>
    <details><summary>Video tools</summary><nav><button id="previousFrame">−1 frame</button><button id="nextFrame">+1 frame</button></nav>
    <select id="fps" aria-label="Frame rate"><option value="0">Auto (30 fps fallback)</option><option>24</option><option>25</option><option>30</option><option>60</option></select>
    <label>Brightness<input type="range" min="50" max="160" value="100" id="brightness"></label>
    <label>Contrast<input type="range" min="50" max="160" value="100" id="contrast"></label>
    <label>Saturation<input type="range" min="0" max="200" value="100" id="saturate"></label><button id="clearFilter">Restore original</button></details>
    <button id="resetVolume">Restore site volume</button>
    <details><summary>Sound and output</summary>
      <p>Use effects on same-origin media. Reload to detach effects if the site switches sources.</p>
      <button id="effects">Enable equalizer</button>
      <fieldset id="bands" disabled style="border:none;padding:0">
        <select id="preset" aria-label="Equalizer preset"><option>Flat</option><option>Bass</option><option>Voice</option><option>Treble</option><option>Dialogue</option><option>Cinema</option><option>Night</option><option disabled>Custom</option></select>
        <label>Bass<input id="Bass" type="range" min="-12" max="12"><span></span></label>
        <label>Voice<input id="Voice" type="range" min="-12" max="12"><span></span></label>
        <label>Treble<input id="Treble" type="range" min="-12" max="12"><span></span></label>
        <label>Normalize loudness<input id="norm" type="checkbox" style="flex:none"></label>
      <label>Balance<input id="balance" type="range" min="-100" max="100" value="0"><span id="panValue">Center</span></label>
        <label>Compression<input id="ratio" type="range" min="1" max="12" value="4"><span id="ratioValue"></span></label>
        <button id="flatMix">Reset mix</button></fieldset>
      <button id="outputs">Find speakers</button>
      <select id="sink" aria-label="Audio output" disabled><option value="">System default</option></select>
      <output id="audioMsg" role="status"></output>
    </details>
    <details><summary>Subtitles</summary>
      <select id="track" aria-label="Subtitle track"></select>
      <label>Size<select id="size" style="width:65%"><option value="">Site default</option><option>16px</option><option>22px</option><option>30px</option><option>40px</option></select></label>
      <label>Text<select id="ink" style="width:65%"><option value="">Site default</option><option>white</option><option>yellow</option><option>cyan</option></select></label>
      <label>Background<select id="paper" style="width:65%"><option value="">Site default</option><option>black</option><option value="#0009">Translucent</option><option>transparent</option></select></label>
      <label>Delay<input id="delay" type="range" min="-10" max="10" step="0.1"><span id="shift"></span></label>
      <button id="resetCaptions">Reset style and delay</button>
      <p id="cueNote"></p>
    </details>
    <details><summary>Playback statistics</summary><p style="white-space:pre-line" id="stats"></p></details>
    <label>Auto-recover stalls<input type="checkbox" style="flex:none" id="recover"></label>
    <p id="recovery"></p>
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
  let cinemaPlayer, restore=[];
  function exitCinema(){
    for(const undo of restore.splice(0))undo();
    cinemaPlayer=null;
    $('cinema').textContent='Cinema';
  }
  function cinema(p){
    if(cinemaPlayer){exitCinema();return}
    cinemaPlayer=p;
    $('cinema').textContent='Exit cinema';
    for(let element=p;element;){
      const doc=element.ownerDocument;
      const style=doc.createElement('style');
      style.textContent='[data-nexora-cinema]{position:fixed!important;inset:0!important;width:100vw!important;height:100vh!important;max-width:none!important;max-height:none!important;margin:0!important;object-fit:contain!important;background:black!important;z-index:2147483646!important}';
      doc.documentElement.appendChild(style);
      element.setAttribute('data-nexora-cinema','');
      const escape=e=>{if(e.key==='Escape')exitCinema()};
      doc.addEventListener('keydown',escape,true);
      const item=element;
      restore.push(()=>{item.removeAttribute('data-nexora-cinema');style.remove();doc.removeEventListener('keydown',escape,true)});
      element=doc.defaultView.frameElement;
    }
  }
  function capture(p){
    if(p.mediaKeys || !p.videoWidth || p.videoWidth*p.videoHeight>33554432)throw Error();
    const c=document.createElement('canvas');
    c.width=p.videoWidth;c.height=p.videoHeight;
    c.getContext('2d').drawImage(p,0,0);
    c.toBlob(blob=>{
      if(!blob){$('status').textContent='Frame unavailable';return}
      const a=document.createElement('a');
      a.href=URL.createObjectURL(blob);a.download='Nexora-'+Math.floor(p.currentTime)+'s.png';
      a.click();setTimeout(()=>URL.revokeObjectURL(a.href),30000);
    });
  }
  for(const speed of [.25,.5,.75,1,1.25,1.5,1.75,2,2.5,3,3.5,4])$('speed').add(new Option(speed+'×',speed));
  function playback(p){
    if(cinemaPlayer && cinemaPlayer!==p)exitCinema();
    for(const key of ['mute','loop','speed'])$(key).disabled=!p;
    $('full').disabled=!p?.requestFullscreen || !p.ownerDocument.fullscreenEnabled;
    $('cinema').disabled=p?.localName!=='video';
    $('capture').disabled=!p?.videoWidth || !!p.mediaKeys;
    const seek=$('seek');
    seek.disabled=!p?.seekable.length;
    if(!p)return;
    $('loop').textContent=p.loop?'Loop on':'Loop off';
    $('mute').textContent=p.muted?'Unmute':'Mute';
    if(root.activeElement!==$('speed'))$('speed').value=p.playbackRate;
    $('duration').textContent=Number.isFinite(p.duration)?Math.floor(p.duration)+'s':'Live';
    if(!seek.disabled && !seek.matches(':active')){
      seek.min=p.seekable.start(0);seek.max=p.seekable.end(p.seekable.length-1);seek.value=p.currentTime;
    }
  }
  $('speed').onchange=()=>{try{current.playbackRate=Number($('speed').value)}catch{$('status').textContent='Speed unavailable'}};
  $('seek').onchange=()=>{if(current)current.currentTime=Number($('seek').value)};
  const graphs=state.graphs ||= new WeakMap();
  const keys=['Bass','Voice','Treble'];
  const presets={Flat:[0,0,0],Bass:[5,-1,0],Voice:[-3,4,1],Treble:[0,0,4],Dialogue:[-4,5,1],Cinema:[4,1,3],Night:[-6,2,-2]};
  function route(g){
    g.src.disconnect();
    g.tail.disconnect();
    if(!g.enabled){g.src.connect(g.ctx.destination);return}
    g.src.connect(g.filters[0]);
    g.tail.connect(g.panner|| (g.norm?g.compressor:g.ctx.destination));
    if(g.panner){g.panner.disconnect();g.panner.connect(g.norm?g.compressor:g.ctx.destination);}
  }
  function sound(p){
    const g=graphs.get(p);
    $('effects').disabled=!p || (!g && (!window.AudioContext || !!p.mediaKeys || !!p.srcObject));
    $('effects').textContent=g?.enabled?'Bypass effects':'Enable equalizer';
    $('bands').disabled=!g?.enabled;
    $('balance').disabled=!g?.panner;
    $('balance').value=Math.round((g?.pan||0)*100);
    $('panValue').textContent=g?.pan?Math.abs($('balance').value)+(g.pan<0?' L':' R'):'Center';
    $('ratio').disabled=!g?.norm;
    $('ratio').value=g?.ratio||4;
    $('ratioValue').textContent=$('ratio').value+'∶1';
    $('norm').checked=!!g?.norm;
    $('preset').value=g?.preset||'Flat';
    keys.forEach((key,i)=>{
      const value=g?.values[i]??0;
      $(key).value=value;
      $(key).nextElementSibling.textContent=value+' dB';
    });
    $('outputs').disabled=!p || !navigator.mediaDevices?.enumerateDevices || !(g?.ctx||p).setSinkId;
    $('sink').disabled=$('outputs').disabled || $('sink').options.length<2;
    if(root.activeElement!==$('sink'))$('sink').value=(g?.ctx||p)?.sinkId||'';
  }
  $('effects').onclick=async()=>{
    const p=current;
    $('audioMsg').textContent='';
    let g=graphs.get(p),ctx;
    try{
      if(!g){
        const url=new URL(p.currentSrc);
        if(!['https:','http:','blob:'].includes(url.protocol)||url.origin!==location.origin||p.mediaKeys||p.srcObject)throw Error();
        ctx=new AudioContext();
        await ctx.resume();
        if(p.sinkId)await ctx.setSinkId(p.sinkId);
        if(!p.isConnected || p.currentSrc!==url.href || p.mediaKeys || graphs.has(p))throw Error();
        const filters=['lowshelf','peaking','highshelf'].map((type,i)=>{
          const f=ctx.createBiquadFilter();f.type=type;f.frequency.value=[150,1600,6500][i];return f;
        });
        filters[0].connect(filters[1]).connect(filters[2]);
        const compressor=ctx.createDynamicsCompressor();
        compressor.threshold.value=-20;compressor.ratio.value=4;
        compressor.connect(ctx.destination);
        const panner=ctx.createStereoPanner?.();
        const src=ctx.createMediaElementSource(p);
        src.connect(ctx.destination);
        g={ctx,src,panner,filters,tail:filters[2],compressor,norm:false,enabled:false,preset:'Flat',values:[0,0,0]};
        graphs.set(p,g);
      } else await g.ctx.resume();
      g.enabled=!g.enabled;
      route(g);
    }catch{
      if(ctx&&!g)ctx.close().catch(()=>{});
      $('audioMsg').textContent='Effects unavailable for this source, output or engine.';
    }
    sound(current);
  };
  function gains(preset){
    const g=graphs.get(current);
    if(!g)return;
    g.preset=preset;
    g.values=presets[preset]||keys.map(k=>Number($(k).value));
    g.filters.forEach((f,i)=>f.gain.setTargetAtTime(g.values[i],g.ctx.currentTime,0.02));
    sound(current);
  }
  for(const k of keys)$(k).oninput=()=>gains('Custom');
  $('balance').oninput=()=>{const g=graphs.get(current);if(g?.panner){g.pan=Number($('balance').value)/100;g.panner.pan.setTargetAtTime(g.pan,g.ctx.currentTime,.02);sound(current)}};
  $('ratio').oninput=()=>{const g=graphs.get(current);if(g){g.ratio=Number($('ratio').value);g.compressor.ratio.setTargetAtTime(g.ratio,g.ctx.currentTime,.02);sound(current)}};
  $('flatMix').onclick=()=>{const g=graphs.get(current);if(!g)return;
    g.norm=false;g.pan=0;g.ratio=4;g.panner?.pan.setTargetAtTime(0,g.ctx.currentTime,.02);g.compressor.ratio.setTargetAtTime(4,g.ctx.currentTime,.02);gains('Flat');route(g)};
  $('preset').onchange=()=>gains($('preset').value);
  $('norm').onchange=()=>{const g=graphs.get(current);if(g){g.norm=$('norm').checked;route(g);sound(current)}};
  $('outputs').onclick=async()=>{
    try{
      const devices=navigator.mediaDevices;
      const selected=devices.selectAudioOutput?await devices.selectAudioOutput():null;
      const list=await devices.enumerateDevices();
      const sink=$('sink');
      sink.replaceChildren(new Option('System default',''));
      const seen=new Set(['','default']);
      for(const d of [selected,...list]){
        if(d?.kind!=='audiooutput'||seen.has(d.deviceId))continue;
        sink.add(new Option(d.label||'Speaker '+sink.options.length,d.deviceId));seen.add(d.deviceId);
      }
      $('audioMsg').textContent=sink.options.length>1?'Choose an output above.':'No additional speakers available.';
      sound(current);
    }catch{$('audioMsg').textContent='Output selection canceled or blocked.'}
  };
  $('sink').onchange=async()=>{
    try{await (graphs.get(current)?.ctx||current).setSinkId($('sink').value);$('audioMsg').textContent='Output changed.'}
    catch{$('audioMsg').textContent='Output switch unavailable.'}
    sound(current);
  };
  const captions=state.captions ||= new WeakMap();
  const offsets=state.offsets ||= new WeakMap();
  const originals=state.originals ||= new WeakMap();
  let tracks=[], lastSample;
  function timing(track,delay){
    if(!track?.cues)return;
    try{
      for(const cue of Array.from(track.cues)){
        if(!originals.has(cue))originals.set(cue,[cue.startTime,cue.endTime]);
        const [start,end]=originals.get(cue);
        if(!Number.isFinite(end))continue;
        if(delay>0)cue.endTime=end+delay;
        cue.startTime=Math.max(0,start+delay);
        cue.endTime=Math.max(0,end+delay);
      }
      offsets.set(track,delay);
    }catch{$('status').textContent='This track restricts subtitle timing.'}
  }
  const activeTrack=()=>tracks.find(t=>t.mode==='showing');
  const styles=['size','ink','paper'];
  function styleCues(){
    if(!current)return;
    const doc=current.ownerDocument;
    const config=captions.get(current)||{style:doc.createElement('style'),id:'nx'+Math.random().toString(36).slice(2)};
    config.values=styles.map(k=>$(k).value);
    const [size,color,background]=config.values;
    if(!size&&!color&&!background){
      config.style.remove();current.removeAttribute('data-nx-cues');captions.delete(current);return;
    }
    current.setAttribute('data-nx-cues',config.id);
    config.style.textContent='video[data-nx-cues="'+config.id+'"]::cue{'+
      (size?'font-size:'+size+'!important;':'')+(color?'color:'+color+'!important;':'')+
      (background?'background-color:'+background+'!important;':'')+'}';
    doc.documentElement.appendChild(config.style);
    captions.set(current,config);
  }
  for(const k of styles)$(k).onchange=styleCues;
  $('track').onchange=()=>{
    const choice=Number($('track').value);
    tracks.forEach((t,i)=>t.mode=i===choice?'showing':'disabled');
    subtitles(current);
  };
  $('delay').oninput=()=>{$('shift').textContent=$('delay').value+'s'};
  $('delay').onchange=()=>timing(activeTrack(),Number($('delay').value));
  $('resetCaptions').onclick=()=>{
    for(const k of styles)$(k).value='';
    styleCues();
    for(const t of tracks)if(offsets.has(t))timing(t,0);
    subtitles(current);
  };
  function subtitles(p){
    const list=Array.from(p?.textTracks||[]).filter(t=>['subtitles','captions'].includes(t.kind));
    const select=$('track');
    if(!select.options.length||list.length!==tracks.length||list.some((t,i)=>t!==tracks[i])){
      tracks=list;
      select.replaceChildren(new Option(tracks.length?'Off':'No native subtitles','-1'));
      tracks.forEach((t,i)=>select.add(new Option(t.label||t.language||'Track '+(i+1),i)));
    }
    const t=activeTrack();
    select.disabled=!tracks.length;
    if(root.activeElement!==select)select.value=tracks.indexOf(t);
    styles.forEach((k,i)=>{
      $(k).disabled=!p;
      if(root.activeElement!==$(k))$(k).value=captions.get(p)?.values[i]||'';
    });
    $('delay').disabled=!t?.cues?.length;
    if(!$('delay').matches(':active')){
      $('delay').value=offsets.get(t)||0;
      $('shift').textContent=$('delay').value+'s';
    }
    $('cueNote').textContent=tracks.length?'Delay changes loaded cues only. Positive values show subtitles later.':'Use the site controls for custom subtitles.';
  }
  function statistics(p){
    if(!p){$('stats').textContent='No player';lastSample=null;return}
    const q=p.getVideoPlaybackQuality?.(), now=performance.now();
    let ahead=0;
    for(let i=0;i<p.buffered.length;i++)if(p.buffered.start(i)<=p.currentTime && p.currentTime<=p.buffered.end(i))ahead=p.buffered.end(i)-p.currentTime;
    const wait=p.ownerDocument.defaultView.__nexoraWaitingMs?.(p);
    let fps='Unavailable';
    if(q){
      const frames=q.totalVideoFrames-q.droppedVideoFrames;
      if(lastSample?.p!==p||lastSample.src!==p.currentSrc||frames<lastSample.frames)lastSample={p,src:p.currentSrc,now,frames,fps};
      if(now-lastSample.now>=800){
        fps=((frames-lastSample.frames)*1000/(now-lastSample.now)).toFixed(1);
        lastSample={p,src:p.currentSrc,now,frames,fps};
      }else fps=lastSample.fps;
    }
    $('stats').textContent=[
      'Resolution · '+(p.videoHeight?p.videoWidth+' × '+p.videoHeight:'Unavailable'),
      'Presented FPS · '+fps,
      'Total frames · '+(q?.totalVideoFrames??'Unavailable'),
      'Dropped · '+(q?q.droppedVideoFrames+(q.totalVideoFrames?' ('+(100*q.droppedVideoFrames/q.totalVideoFrames).toFixed(2)+'%)':''):'Unavailable'),
      'Buffered ahead · '+ahead.toFixed(1)+'s',
      'Waiting time · '+(Number.isFinite(wait)?(wait/1000).toFixed(2)+'s':'Unavailable')
    ].join('\n');
  }
  function watch(p){
    state.stopWatch?.();
    if(!p)return;
    const previousPreload=p.getAttribute("preload");let requested=false;
    let attempts=0, pending, start, last, src=p.currentSrc;
    function cancel(){clearTimeout(pending);pending=null}
    function stop(){
      cancel();
      for(const type of ['waiting','stalled','playing','pause','ended','emptied','error','timeupdate'])p.removeEventListener(type,onEvent);
      window.removeEventListener('pagehide',stop);
      if(requested&&p.preload==='auto'){if(previousPreload==null)p.removeAttribute('preload');else p.setAttribute('preload',previousPreload)}
      state.onFreeze=state.stopWatch=state.watched=null;
      state.recovery='';
    }
    function eligible(){
      return p.isConnected&&!p.paused&&!p.ended&&!p.seeking&&!p.error&&!p.mediaKeys&&!p.srcObject&&p.currentSrc===src;
    }
    function schedule(){
      if(pending||attempts>=2||!eligible())return;
      if(p.readyState<3&&p.preload!=='auto'&&!p.currentSrc.startsWith('blob:')){p.preload='auto';requested=true}
      last=p.currentTime;start=performance.now();
      state.recovery='Watching for progress…';
      pending=setTimeout(retry,attempts?16000:8000);
    }
    function retry(){
      pending=null;
      if(!p.isConnected||src!==p.currentSrc){stop();return}
      if(!eligible()||Math.abs(last-p.currentTime)>.05){state.recovery='';return}
      attempts++;
      try{
        for(let i=0;i<p.buffered.length;i++){
          const from=p.buffered.start(i),to=p.buffered.end(i);
          if(from<=last+.25 && to>last+.05 && p.seekable.length){
            p.currentTime=Math.max(from,last+.04);
            break;
          }
        }
        p.play()?.catch(()=>{if(state.watched===p)state.recovery='Resume blocked. Use the site player.'});
      }catch{}
      schedule();
      if(attempts>=2)state.recovery='Two attempts made. Use the site controls if still stalled.';
    }
    function onEvent(e){
      if(e.type==='emptied'||e.type==='error'||!p.isConnected||src!==p.currentSrc)return stop();
      if(e.type==='waiting'||e.type==='stalled')return schedule();
      if(e.type==='timeupdate'){
        if(Math.abs(last-p.currentTime)<.5)return;
        if(performance.now()-start>30000)attempts=0;
      }
      if(e.type==='playing'&&pending)return;
      cancel();state.recovery='';
    }
    state.onFreeze=()=>{
      if(!eligible()||attempts>=2||pending)return;
      attempts++;
      try{if(p.seekable.length&&p.readyState>=2)p.currentTime+=.04;p.play()?.catch(()=>{})}catch{}
    };
    state.stopWatch=stop;state.watched=p;
    for(const type of ['waiting','stalled','playing','pause','ended','emptied','error','timeupdate'])p.addEventListener(type,onEvent);
    window.addEventListener('pagehide',stop);
    if(p.readyState<3)schedule();
  }
  $('recover').onchange=()=>watch($('recover').checked?current:null);
  function recovery(p){
    if(state.watched&&!state.watched.isConnected)state.stopWatch?.();
    $('recover').disabled=!p?.currentSrc||!!p.mediaKeys||!!p.srcObject;
    $('recover').checked=!!p&&p===state.watched;
    $('recovery').textContent=state.recovery|| (state.watched?'Monitoring one player until the source changes.':'Retry stalled playback twice without reloading the page.');
  }
  let measured,unfilter,tracked;
  const controls=['brightness','contrast','saturate'];
  function restoreVideo(){
    unfilter?.();unfilter=null;
    controls.forEach(k=>$(k).value=100);
  }
  $('clearFilter').onclick=restoreVideo;
  for(const key of controls)$(key).oninput=()=>{
    const p=current;if(!p?.videoWidth)return;
    if(!unfilter){
      const old=p.style.filter,priority=p.style.getPropertyPriority('filter');
      unfilter=()=>p.style.setProperty('filter',old,priority);
    }
    p.style.setProperty('filter',controls.map(k=>k+'('+$(k).value+'%)').join(' '),'important');
  };
  function track(p){
    if(tracked===p)return;
    restoreVideo();tracked=p;measured=null;
    if(!p?.requestVideoFrameCallback)return;
    p.requestVideoFrameCallback((_,a)=>{if(tracked===p)p.requestVideoFrameCallback((_,b)=>{
      const t=(b.mediaTime-a.mediaTime)/(b.presentedFrames-a.presentedFrames);
      if(tracked===p&&t>=1/240&&t<=.1)measured=t;
    })});
  }
  for(const [button,dir] of [['previousFrame',-1],['nextFrame',1]])$(button).onclick=()=>{
    const p=current;
    if(!p?.videoWidth||!p.seekable.length){$('status').textContent='Choose a seekable video first.';return}
    p.pause();
    const delta=Number($('fps').value)?1/Number($('fps').value):(measured||1/30);
    p.currentTime=Math.min(p.seekable.end(p.seekable.length-1),Math.max(p.seekable.start(0),p.currentTime+dir*delta));
  };
  let frames=[],expanded,undoFrame;
  function listFrames(){
    if(expanded&&!expanded.isConnected)restoreFrame();
    const next=Array.from(document.querySelectorAll('iframe,frame')).filter(f=>f.clientWidth>=160&&f.clientHeight>=90);
    $('frameTools').hidden=!next.length;
    if(frames.length===next.length&&next.every((f,i)=>frames[i]===f))return;
    const selected=frames[$('frameList').selectedIndex];
    frames=next;
    $('frameList').textContent='';
    frames.forEach((f,i)=>$('frameList').add(new Option((f.title||'Frame '+(i+1)).slice(0,60)+' · '+f.clientWidth+' × '+f.clientHeight,i)));
    $('frameList').selectedIndex=Math.max(0,frames.indexOf(selected));
  }
  function restoreFrame(){
    undoFrame?.();expanded=undoFrame=null;
    $('expandFrame').textContent='Expand frame';
    window.removeEventListener('keydown',escapeFrame,true);
  }
  function escapeFrame(e){if(e.key==='Escape')restoreFrame()}
  $('focusFrame').onclick=()=>{
    const f=frames[$('frameList').selectedIndex];if(!f?.isConnected)return;
    $('close').click();f.scrollIntoView({block:'center'});f.focus({preventScroll:true});
  };
  $('expandFrame').onclick=()=>{
    if(expanded)return restoreFrame();
    const f=frames[$('frameList').selectedIndex];if(!f?.isConnected)return;
    const saved=[];
    for(const [key,value] of Object.entries({position:'fixed',inset:'0',width:'100vw',height:'100vh','max-width':'none','max-height':'none','z-index':'2147483645',margin:'0',transform:'none'})){
      const old=f.style.getPropertyValue(key),priority=f.style.getPropertyPriority(key);
      saved.push(()=>f.style.setProperty(key,old,priority));f.style.setProperty(key,value,'important');
    }
    expanded=f;undoFrame=()=>saved.reverse().forEach(fn=>fn());
    $('expandFrame').textContent='Restore frame';window.addEventListener('keydown',escapeFrame,true);
  };
  const prior = document.activeElement;
  $('decode').onclick=async()=>{
    const p=current,cap=navigator.mediaCapabilities,out=$('decodeStatus');
    if(!p?.videoWidth||!cap?.decodingInfo){out.textContent='No video dimensions or decoder API available.';return}
    const width=p.videoWidth,height=p.videoHeight;
    const results=[];
    for(const [name,contentType] of [['H.264','video/mp4; codecs="avc1.640033"'],['VP9','video/webm; codecs="vp09.00.51.08"'],['AV1','video/mp4; codecs="av01.0.13M.08"']]){
      try{
        const r=await cap.decodingInfo({type:'file',video:{contentType,width,height,bitrate:Math.round(width*height*3),framerate:30}});
        results.push(name+' '+(!r.supported?'unsupported':(r.smooth?'smooth':'may stutter')+(r.powerEfficient?', efficient':'')));
      }catch{results.push(name+' unknown')}
    }
    if(current===p)out.textContent=' Estimates at '+width+'×'+height+' 30 fps · '+results.join(' · ');
  };
  let frameCheckpoint, resumeTime, offered;
  function stream(p){
    const now=performance.now(),q=p?.getVideoPlaybackQuality?.();
    let buffer=0;
    if(p)for(let i=0;i<p.buffered.length;i++){
      if(p.buffered.start(i)<=p.currentTime&&p.buffered.end(i)>=p.currentTime)buffer=p.buffered.end(i)-p.currentTime;
    }
    let frozen=false;
    if(!document.hidden&&p?.videoWidth&&!p.paused&&!p.seeking&&!p.ended&&q?.totalVideoFrames){
      if(frameCheckpoint?.p!==p||frameCheckpoint.src!==p.currentSrc||frameCheckpoint.frames!==q.totalVideoFrames)
        frameCheckpoint={p,src:p.currentSrc,frames:q.totalVideoFrames,now};
      else frozen=now-frameCheckpoint.now>6000;
      if(frozen&&state.watched===p)state.onFreeze?.();
    }else frameCheckpoint=null;
    $('health').textContent=p?(frozen?'Possible freeze · ':'')+buffer.toFixed(1)+'s buffered':'';
    const ok=!!p&&location.protocol==='https:'&&p.currentSrc&&!p.mediaKeys&&!p.srcObject&&Number.isFinite(p.duration)&&p.duration>30;
    $('remember').disabled=!ok;
    if(!ok){$('remember').checked=false;$('resumeHere').hidden=true;return}
    try{
      const enabled=localStorage.getItem('nx-resume')==='on';
      $('remember').checked=enabled;
      const id=location.pathname+'|'+Math.round(p.duration);
      if(!enabled){$('resumeHere').hidden=true;offered=null;return}
      if(offered!==id){
        offered=id;const record=JSON.parse(localStorage.getItem('nx-last')||'null');
        resumeTime=record?.id===id?Number(record.time):0;
        $('resumeHere').hidden=!(resumeTime>5&&resumeTime<p.duration-5&&p.currentTime<5);
        $('resumeHere').textContent='Resume at '+Math.floor(resumeTime)+'s';
      }
      if(p.currentTime>=5)$('resumeHere').hidden=true;
      if(!p.paused&&p.currentTime>5&&p.currentTime<p.duration-5&&now-(state.lastWrite||-5000)>5000){
        localStorage.setItem('nx-last',JSON.stringify({id,time:p.currentTime}));state.lastWrite=now;
      }
      if(p.ended)localStorage.removeItem('nx-last');
    }catch{$('remember').disabled=true}
  }
  $('remember').onchange=()=>{
    try{if($('remember').checked)localStorage.setItem('nx-resume','on');
      else{localStorage.removeItem('nx-resume');localStorage.removeItem('nx-last')}
    }catch{$('status').textContent='Site storage unavailable'}
    stream(current);
  };
  $('resumeHere').onclick=async()=>{
    try{current.currentTime=resumeTime;await current.play()}catch{$('status').textContent='Use the site play button'}
    $('resumeHere').hidden=true;
  };
  function scan() {
    if (!host.isConnected) { restoreVideo();restoreFrame();exitCinema();clearInterval(timer); return; }
    listFrames();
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
    track(current);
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
    playback(current);
    sound(current);
    subtitles(current);statistics(current);
    recovery(current);stream(current);
    if(!current){$('quality').textContent='No accessible media on this page.';return}
    const q=current.getVideoPlaybackQuality?.();
    $('quality').textContent=(current.videoHeight?current.videoWidth+' × '+current.videoHeight:'Audio or loading')+
      ' · '+Math.floor(current.currentTime)+'s · '+(q?q.droppedVideoFrames+' dropped / '+q.totalVideoFrames+' frames':'Frame counts unavailable');
    $('toggle').textContent=current.paused?'Play':'Pause';
    const vol=Math.round((limit??current.volume)*100);
    $('volume').value=vol;$('level').textContent=vol+'%';
  }
  $('players').onchange=()=>{$('decodeStatus').textContent='';current=players[$('players').selectedIndex];scan()};
  $('volume').oninput=()=>{limit=Number($('volume').value)/100;
    if(window.__nexoraMix) window.__nexoraMix.set(limit);
    else for(const p of players)p.volume=limit;
    scan();
  };
  $('resetVolume').onclick=()=>{limit=undefined;window.__nexoraMix.set();scan()};
  for(const cmd of ['back','next','toggle','pip','loop','mute','cinema','capture','full']) $(cmd).onclick=async()=>{
    const p=current;
    if(!p?.isConnected){scan();return}
    $('status').textContent='';
    try{
      if(cmd==='toggle'){if(p.paused)await p.play();else p.pause()}
      else if(cmd==='loop')p.loop=!p.loop;
      else if(cmd==='mute')p.muted=!p.muted;
      else if(cmd==='cinema')cinema(p);
      else if(cmd==='capture')capture(p);
      else if(cmd==='full')await p.requestFullscreen();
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
  $('close').onclick=()=>{restoreVideo();restoreFrame();exitCinema();clearInterval(timer);host.remove();prior?.focus?.({preventScroll:true})};
  root.addEventListener('keydown',e=>{e.stopPropagation();if(e.key==='Escape')$('close').click()});
  document.documentElement.appendChild(host);
  scan();timer=setInterval(scan,1000);$('close').focus();
})();