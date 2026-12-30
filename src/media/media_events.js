(() => {
    if (window.__nexoraMediaEvents) return;
    window.__nexoraMediaEvents = true;
    const send = (action, value) => window.chrome?.webview?.postMessage(JSON.stringify({action, value}));
    // No field names or values cross the bridge. Protect edited pages until navigation.
    if (window === top) {
        const edited = event => {
            if (!event.isTrusted || !(event.target?.isContentEditable ||
                event.target?.matches?.('input,textarea,select'))) return;
            send('form_edited', true);
            removeEventListener('input', edited, true);
        };
        addEventListener('input', edited, true);
    }
    // Take a small, text-only snapshot of an article when it leaves the screen.
    if (window === top) addEventListener('visibilitychange', () => {
        if (!document.hidden || !/^https?:$/.test(location.protocol)) return;
        const p = document.querySelector('article p,main p');
        if (p && !p.isContentEditable && !p.closest('form,[hidden],[aria-hidden="true"]')) {
            send('page_excerpt', (p.textContent || '').slice(0, 180));
        }
    });
    if (window === top) {
        const reportLoad = () => setTimeout(() => {
            const nav = performance.getEntriesByType?.('navigation')?.[0];
            if (!nav?.loadEventEnd) return;
            const resources = performance.getEntriesByType('resource');
            const bytes = resources.reduce((total,r) => total + (r.transferSize || 0), nav.transferSize || 0);
            send('page_metrics', [Math.round(nav.loadEventEnd),resources.length,bytes]);
        }, 0);
        if (document.readyState === 'complete') reportLoad();
        else addEventListener('load', reportLoad, {once:true});
    }
    if (window === top) {
        // Keep volume local to this document. Do not write the site's mute flag.
        const initial = new WeakMap();
        let level;
        function apply(player) {
            if (level == null) return;
            if (!initial.has(player)) initial.set(player,player.volume);
            try { player.volume = level; } catch {}
        }
        function set(value) {
            if (value != null && (!Number.isFinite(value) || value < 0 || value > 1)) return;
            level = value;
            function visit(doc) {
                if (!doc) return;
                for (const p of doc.querySelectorAll('audio,video')) {
                    if (level != null) apply(p);
                    else if (initial.has(p)) {
                        try {p.volume = initial.get(p)} catch {}
                        initial.delete(p);
                    }
                }
                for (const frame of doc.querySelectorAll('iframe,frame')) {
                    try { visit(frame.contentDocument); } catch {}
                }
            }
            visit(document);
        }
        window.__nexoraMix = {set,apply,get level(){return level}};
        addEventListener('load', e=>{
            if(level!=null && e.target?.matches?.('iframe,frame'))set(level);
        },true);
    }
    addEventListener('play', e=>{
        if (!(e.target instanceof HTMLMediaElement))return;
        try {top.__nexoraMix?.apply(e.target)} catch {}
    },true);
    const samples = new WeakMap(), playing = new Set(), children = new Map();
    window.__nexoraWaitingMs = player => {
        const s = samples.get(player);
        if (s && s.src === player.currentSrc) return s.buffered + (s.since === null ? 0 : performance.now()-s.since);
    };
    let selected, active, pip = false, lastStats, lastPip;
    function publish() {
        for (const p of playing) {
            if (!p.isConnected || p.paused || p.ended || p.error) playing.delete(p);
        }
        if (!playing.has(selected)) selected = [...playing].pop();
        if (children.size) {
            const present = new Set(Array.from(document.querySelectorAll('iframe,frame'), f => f.contentWindow));
            for (const child of children.keys()) if (!present.has(child)) children.delete(child);
        }
        const live = !!selected || children.size > 0;
        const state = samples.get(selected);
        const q = selected?.getVideoPlaybackQuality?.();
        const stats = q && state ? [q.totalVideoFrames,q.droppedVideoFrames,Math.round(state.buffered +
            (state.since === null ? 0 : performance.now()-state.since))] :
            (!selected && [...children.values()].pop()?.stats || null);
        const inPip = pip || [...children.values()].some(c => c.pip);
        // Frame counters are newly allocated on each sample. Compare values so DOM
        // churn cannot generate a flood of identical cross-frame or native messages.
        if (active === live && lastPip === inPip && (lastStats === stats ||
            (stats && lastStats && stats.every((v,i)=>v === lastStats[i])))) return;
        if (window !== parent) {
            // Forward numeric counters only. The parent validates the actual frame.
            parent.postMessage({nexoraMedia:1, live, stats, pip:inPip}, '*');
        } else {
            if (active !== live) send('media_active',live);
            if (lastPip !== inPip) send('pip_state',inPip);
            if (lastStats !== stats) send('playback',stats);
        }
        active = live;
        lastStats = stats;
        lastPip = inPip;
    }
    addEventListener('message', e => {
        const data = e.data;
        if (data?.nexoraMedia !== 1 ||
            ![...document.querySelectorAll('iframe,frame')].some(f => f.contentWindow === e.source)) return;
        if (data.live === true) {
            const stats = Array.isArray(data.stats) && data.stats.length===3 &&
                data.stats.every(n => Number.isSafeInteger(n) && n >= 0) ? data.stats : null;
            children.set(e.source,{stats,pip:data.pip===true});
        } else children.delete(e.source);
        publish();
    });
    let cleanup;
    new MutationObserver(records => {
        if (!cleanup && (playing.size || children.size) && records.some(r => r.removedNodes.length)) {
            cleanup = setTimeout(() => { cleanup = undefined; publish(); }, 180);
        }
    }).observe(document,{childList:true,subtree:true});
    // A navigating iframe can keep the same WindowProxy. Drop the old document's
    // state and ask its replacement to report once, without touching player focus.
    addEventListener('load', event => {
        const frame = event.target;
        if (!frame?.matches?.('iframe,frame') || !frame.contentWindow) return;
        if (children.delete(frame.contentWindow)) publish();
        frame.contentWindow.postMessage({nexoraMediaRefresh:1}, '*');
    }, true);
    addEventListener('message', event => {
        if (window !== parent && event.source === parent && event.data?.nexoraMediaRefresh === 1) {
            active = undefined;
            publish();
        }
    });
    function sample({target:p,type}) {
        if (!(p instanceof HTMLMediaElement)) return;
        const now = performance.now();
        let s = samples.get(p);
        if (!s || s.src !== p.currentSrc || type === 'emptied') {
            s = {src:p.currentSrc,last:-Infinity,since:null,buffered:0};
            samples.set(p,s);
        }
        if (type === 'timeupdate' && now - s.last < 3000) return;
        s.last = now;
        if (type === 'waiting' && s.since === null && !p.paused) s.since = now;
        if (s.since !== null && ['playing','pause','ended','error'].includes(type)) {
            s.buffered += now - s.since;
            s.since = null;
        }
        if (!p.paused && !p.ended && !p.error && type !== 'emptied') playing.add(p);
        else playing.delete(p);
        if (type === 'playing') selected = p;
        publish();
    }
    for (const type of ['timeupdate','waiting','playing','pause','ended','emptied','error'])
        document.addEventListener(type,sample,true);
    document.addEventListener('enterpictureinpicture', () => {pip=true; publish();}, true);
    document.addEventListener('leavepictureinpicture', () => {pip=false; publish();}, true);
    window.addEventListener('pagehide', () => {
        playing.clear(); children.clear(); pip=false; publish();
    });
    function scan() {
        for (const p of document.querySelectorAll('audio,video')) {
            if (!p.paused && !p.ended) sample({target:p,type:'playing'});
        }
        publish();
    }
    window.addEventListener('pageshow',scan);
    document.addEventListener('visibilitychange', () => {
        if (!document.hidden) scan();
    });
    scan();
})();
