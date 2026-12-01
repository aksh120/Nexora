// Servo 0.8 rasterizes inline SVGs separately from the surrounding HTML.
// Supply inherited icon colors to its SVG renderer and show the guide's SVG fallback.
(() => {
    if (!/(^|\.)youtube\.com$/i.test(location.hostname)) return;

    function paint(svg) {
        const guideIcon = svg.closest('ytd-mini-guide-entry-renderer yt-icon.guide-icon');
        if (guideIcon) guideIcon.hidden = false;
        const parent = svg.parentElement;
        if (!parent) return;
        const style = getComputedStyle(parent);
        svg.setAttribute('color', style.color);
        // Preserve logos and icons with their own explicit palette.
        if (style.fill === style.color || parent.style.fill === 'currentcolor') {
            svg.setAttribute('fill', style.color);
        }
    }

    function scan(root) {
        if (root.matches && root.matches('svg')) paint(root);
        root.querySelectorAll('svg').forEach(paint);
    }

    function start() {
        scan(document);
        new MutationObserver(records => {
            for (const record of records) {
                if (record.type === 'attributes') {
                    scan(record.target);
                    continue;
                }
                for (const node of record.addedNodes) {
                    if (node.nodeType === 1) scan(node);
                }
            }
        }).observe(document.documentElement, {
            subtree: true, childList: true, attributes: true, attributeFilter: ['dark']
        });
    }
    if (document.documentElement) start();
    else document.addEventListener('DOMContentLoaded', start, {once: true});
})();
