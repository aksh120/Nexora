(() => {
    if (window.__nexoraMediaEvents) return;
    window.__nexoraMediaEvents = true;
    const state = value => window.chrome?.webview?.postMessage(JSON.stringify({action: "pip_state", value}));
    document.addEventListener("enterpictureinpicture", () => state(true), true);
    document.addEventListener("leavepictureinpicture", () => state(false), true);
    window.addEventListener("pagehide", () => state(false));
})();
