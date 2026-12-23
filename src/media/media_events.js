(() => {
    if (window.__nexoraMediaEvents) return;
    window.__nexoraMediaEvents = true;
    const send = (action, value) => window.chrome?.webview?.postMessage(JSON.stringify({action, value}));
    const samples = new WeakMap();
    const playing = new Set();
    let selected = null;
    let active = false;
    function activity() {
        for (const p of playing) if (!p.isConnected || p.paused || p.ended) playing.delete(p);
        if (active !== (playing.size > 0)) {
            active = !active;
            send('media_active', active);
        }
    }
    const removed = new MutationObserver(records => {
        if (playing.size && records.some(record => record.removedNodes.length)) {
            activity();
            if (!selected?.isConnected) {
                selected = null;
                send('playback', null);
            }
        }
    });
    removed.observe(document, {childList:true, subtree:true});
    function sample(event) {
        const p = event.target;
        if (!(p instanceof HTMLMediaElement)) return;
        const type = event.type, now = performance.now();
        let s = samples.get(p);
        if (!s || s.src !== p.currentSrc || type === 'emptied') {
            s = {src:p.currentSrc, last:-Infinity, since:null, buffered:0};
            samples.set(p,s);
        }
        if (type === 'timeupdate' && now - s.last < 3000) return;
        s.last = now;
        if (type === 'waiting' && s.since === null && !p.paused) s.since = now;
        if (s.since !== null && ['playing','pause','ended','error'].includes(type)) {
            s.buffered += now - s.since;
            s.since = null;
        }
        if (!p.paused && !p.ended && !p.error) playing.add(p);
        else playing.delete(p);
        activity();
        if (type === 'playing') selected = p;
        else if (!playing.has(selected)) selected = [...playing].pop() || p;
        if (selected !== p && type === 'timeupdate') return;
        const state = samples.get(selected);
        const q = selected.getVideoPlaybackQuality?.();
        send('playback', q && state && selected.isConnected && !selected.error && type !== 'emptied'
            ? [q.totalVideoFrames, q.droppedVideoFrames, Math.round(state.buffered +
                (state.since === null ? 0 : now - state.since))] : null);
    }
    for (const type of ['timeupdate','waiting','playing','pause','ended','emptied','error'])
        document.addEventListener(type,sample,true);
    document.addEventListener('enterpictureinpicture', () => send('pip_state',true), true);
    document.addEventListener('leavepictureinpicture', () => send('pip_state',false), true);
    window.addEventListener('pagehide', () => {
        playing.clear();
        active = false;
        selected = null;
        send('media_active',false);
        send('pip_state',false);
        send('playback',null);
    });
})();
