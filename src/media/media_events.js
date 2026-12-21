(() => {
    if (window.__nexoraMediaEvents) return;
    window.__nexoraMediaEvents = true;
    let last = 0, waitStart = null, buffered = 0;
    const sample = event => {
        const v = event.target;
        if (!(v instanceof HTMLVideoElement)) return;
        const now = performance.now();
        if (event.type === 'waiting' && waitStart === null) waitStart = now;
        if (event.type === 'playing' && waitStart !== null) {
            buffered += now - waitStart;
            waitStart = null;
        }
        if (event.type === 'timeupdate' && now - last < 3000) return;
        last = now;
        const q = v.getVideoPlaybackQuality?.();
        if (q) window.chrome?.webview?.postMessage(JSON.stringify({
            action: "playback", value: [q.totalVideoFrames, q.droppedVideoFrames, Math.round(buffered)]
        }));
    };
    for (const event of ['timeupdate','waiting','playing','pause','ended']) document.addEventListener(event,sample,true);
    const state = value => window.chrome?.webview?.postMessage(JSON.stringify({action: "pip_state", value}));
    document.addEventListener("enterpictureinpicture", () => state(true), true);
    document.addEventListener("leavepictureinpicture", () => state(false), true);
    window.addEventListener("pagehide", () => state(false));
})();
