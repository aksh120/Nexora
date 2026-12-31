function control(command) {
    const players = [];
    function visit(doc) {
        if (!doc) return;
        players.push(...doc.querySelectorAll('video,audio'));
        for (const frame of doc.querySelectorAll('iframe,frame')) {
            try { visit(frame.contentDocument); } catch (_) {}
        }
    }
    visit(document);
    if (command === 'pause') {
        for (const item of players) if (!item.paused) item.pause();
        return;
    }
    const player = players.find(p => !p.paused) ||
        players.find(p => p.currentTime > 0 && !p.ended) || players[0];
    if (!player) return;
    if (command === 'toggle' && !player.paused) { player.pause();return; }
    if (command === 'play' || command === 'toggle') {
        const result = player.play();
        if (result) result.catch(() => {});
    } else if (command === 'back' || command === 'forward') {
        const limit = Number.isFinite(player.duration) ? player.duration : Infinity;
        player.currentTime = Math.max(0, Math.min(limit, player.currentTime + (command === 'back' ? -10 : 10)));
    }
}
