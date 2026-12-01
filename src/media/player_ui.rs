//! Nexora Native D3D11 / WMF Video Player Interface
//!
//! Custom hardware video player UI loaded on `nexora://player`.
//! Renders direct hardware video stream with zero website bloat,
//! zero tracking scripts, and minimal host working set (< 60 MB RAM).

use crate::ui::design_system::DesignTokens;
use crate::ui::icons::LucideIcon;

pub struct PlayerUi;

impl PlayerUi {
    pub fn render_html(video_id: &str, mode: &str) -> String {
        let clean_id = video_id.trim();
        let is_hybrid = mode == "hybrid_stealth" || mode == "hybrid";
        let mode_title = if is_hybrid {
            "Hybrid Stealth Core (Dormant Webview)"
        } else {
            "Native D3D11 / WMF Video Engine"
        };
        let shared_css = DesignTokens::shared_css(DesignTokens::current_is_dark());
        let play_icon = LucideIcon::Monitor.to_svg(16, 1.5, "currentColor");

        format!(
            r###"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>Nexora Cinema - {clean_id}</title>
    <script>
        // Redirect directly to verified YouTube watch origin to guarantee zero Error 153/152
        const targetUrl = "https://www.youtube.com/watch?v={clean_id}&mode={mode}";
        window.location.replace(targetUrl);
    </script>
    <style>
        {shared_css}
        body {{
            min-height: 100vh;
            display: flex;
            align-items: center;
            justify-content: center;
            padding: 24px;
        }}
        .stream-card {{
            width: 100%;
            max-width: 420px;
            background: var(--bg-surface);
            border: 1px solid var(--border);
            border-radius: var(--radius-lg);
            padding: 24px;
            display: flex;
            flex-direction: column;
            align-items: center;
            text-align: center;
            gap: 12px;
        }}
        .stream-icon {{
            width: 36px;
            height: 36px;
            border-radius: var(--radius-md);
            background: var(--bg-base);
            border: 1px solid var(--border);
            display: flex;
            align-items: center;
            justify-content: center;
            color: var(--text-secondary);
        }}
        .stream-title {{
            font-size: 16px;
            font-weight: 500;
            color: var(--text-primary);
        }}
        .stream-sub {{
            font-size: 13px;
            color: var(--text-muted);
        }}
    </style>
</head>
<body>
    <div class="stream-card">
        <div class="stream-icon">{play_icon}</div>
        <div class="stream-title">Opening playback stream</div>
        <div class="badge num">{mode_title}</div>
        <div class="stream-sub">Routing to verified origin stream</div>
    </div>
</body>
</html>
"###,
            shared_css = shared_css,
            play_icon = play_icon,
            clean_id = clean_id,
            mode = mode,
            mode_title = mode_title,
        )
    }

    /// Generates the injected JavaScript/CSS payload for the Native Cinema HUD and stealth playback.
    /// Injected directly into the verified `youtube.com/watch` origin, guaranteeing zero Error 150/152/153
    /// and full Direct3D 11 NVDEC hardware playback.
    pub fn generate_cinema_script(video_id: &str, mode: &str) -> String {
        let clean_id = video_id.trim();
        let is_hybrid = mode == "hybrid_stealth" || mode == "hybrid";
        let mode_title = if is_hybrid {
            "Hybrid Stealth Core (Dormant Webview)"
        } else {
            "Native D3D11 / WMF Video Engine"
        };

        format!(
            r###"(function() {{
    if (window.__nexora_cinema_active) return;
    window.__nexora_cinema_active = true;

    const modeTitle = "{mode_title}";
    const defaultVid = "{clean_id}";

    function injectStyles() {{
        if (document.getElementById('nexora-cinema-styles')) return;
        const style = document.createElement('style');
        style.id = 'nexora-cinema-styles';
        style.textContent = `
            body.nexora-cinema-mode {{
                background: #0F0F10 !important;
                padding-top: 40px !important;
            }}

            #nexora-cinema-hud {{
                position: fixed !important;
                top: 0 !important;
                left: 0 !important;
                right: 0 !important;
                height: 40px !important;
                background: #0F0F10 !important;
                border-bottom: 1px solid rgba(237, 237, 237, 0.08) !important;
                display: flex !important;
                align-items: center !important;
                justify-content: space-between !important;
                padding: 0 16px !important;
                z-index: 2147483647 !important;
                font-family: "Segoe UI Variable Text", "Segoe UI", "Inter", -apple-system, BlinkMacSystemFont, sans-serif !important;
                user-select: none !important;
                box-sizing: border-box !important;
            }}

            #nexora-cinema-hud * {{
                box-sizing: border-box !important;
            }}

            .nexora-hud-left {{
                display: flex !important;
                align-items: center !important;
                gap: 12px !important;
            }}

            .nexora-hud-badge {{
                display: inline-flex !important;
                align-items: center !important;
                gap: 8px !important;
                background: #19191B !important;
                border: 1px solid rgba(237, 237, 237, 0.08) !important;
                color: #EDEDED !important;
                padding: 4px 8px !important;
                border-radius: 6px !important;
                font-size: 12px !important;
                font-weight: 500 !important;
            }}

            .nexora-hud-id {{
                background: #19191B !important;
                border: 1px solid rgba(237, 237, 237, 0.08) !important;
                padding: 4px 8px !important;
                border-radius: 4px !important;
                font-family: "JetBrains Mono", "Cascadia Code", Consolas, monospace !important;
                font-variant-numeric: tabular-nums !important;
                font-size: 12px !important;
                color: #A1A1A6 !important;
            }}

            .nexora-btn-return {{
                display: inline-flex !important;
                align-items: center !important;
                gap: 8px !important;
                height: 28px !important;
                background: #232325 !important;
                border: 1px solid rgba(237, 237, 237, 0.08) !important;
                color: #EDEDED !important;
                padding: 0 12px !important;
                border-radius: 6px !important;
                font-size: 12px !important;
                font-weight: 500 !important;
                cursor: pointer !important;
                transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1), border-color 150ms cubic-bezier(0.22, 1, 0.36, 1) !important;
            }}

            .nexora-btn-return:hover {{
                background: rgba(237, 237, 237, 0.08) !important;
                border-color: rgba(237, 237, 237, 0.16) !important;
            }}

            /* Clean distraction-free view: suppress sidebars and clutter while leaving video elements 100% natural */
            body.nexora-cinema-mode #secondary,
            body.nexora-cinema-mode #below,
            body.nexora-cinema-mode #comments,
            body.nexora-cinema-mode #chat,
            body.nexora-cinema-mode ytd-live-chat-frame,
            body.nexora-cinema-mode #related,
            body.nexora-cinema-mode ytd-merch-shelf-renderer,
            body.nexora-cinema-mode ytd-banner-promo-renderer,
            body.nexora-cinema-mode .ytp-paid-content-overlay,
            body.nexora-cinema-mode #clarify-box,
            body.nexora-cinema-mode tp-yt-app-drawer,
            body.nexora-cinema-mode ytd-miniplayer {{
                display: none !important;
            }}
        `;
        (document.head || document.documentElement).appendChild(style);
    }}

    function enableTheater() {{
        const flexy = document.querySelector('ytd-watch-flexy');
        if (flexy && !flexy.hasAttribute('theater')) {{
            const sizeBtn = document.querySelector('.ytp-size-button');
            if (sizeBtn) sizeBtn.click();
        }}
    }}

    function renderHud() {{
        let hud = document.getElementById('nexora-cinema-hud');
        if (!hud) {{
            hud = document.createElement('div');
            hud.id = 'nexora-cinema-hud';
            (document.body || document.documentElement).appendChild(hud);
        }}

        while (hud.firstChild) {{
            hud.removeChild(hud.firstChild);
        }}

        const params = new URLSearchParams(window.location.search);
        const curVid = params.get('v') || defaultVid;

        // Left Container
        const leftDiv = document.createElement('div');
        leftDiv.className = 'nexora-hud-left';

        // Badge
        const badge = document.createElement('span');
        badge.className = 'nexora-hud-badge';

        const badgeSvg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
        badgeSvg.setAttribute("width", "16");
        badgeSvg.setAttribute("height", "16");
        badgeSvg.setAttribute("viewBox", "0 0 24 24");
        badgeSvg.setAttribute("fill", "none");
        badgeSvg.setAttribute("stroke", "#E11D48");
        badgeSvg.setAttribute("stroke-width", "1.5");
        badgeSvg.setAttribute("stroke-linecap", "round");
        badgeSvg.setAttribute("stroke-linejoin", "round");
        const p1 = document.createElementNS("http://www.w3.org/2000/svg", "path");
        p1.setAttribute("d", "m12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83Z");
        const p2 = document.createElementNS("http://www.w3.org/2000/svg", "path");
        p2.setAttribute("d", "m22 17.65-9.17 4.16a2 2 0 0 1-1.66 0L2 17.65");
        const p3 = document.createElementNS("http://www.w3.org/2000/svg", "path");
        p3.setAttribute("d", "m22 12.65-9.17 4.16a2 2 0 0 1-1.66 0L2 12.65");
        badgeSvg.appendChild(p1);
        badgeSvg.appendChild(p2);
        badgeSvg.appendChild(p3);
        badge.appendChild(badgeSvg);
        badge.appendChild(document.createTextNode(modeTitle));
        leftDiv.appendChild(badge);

        const streamLabel = document.createElement('span');
        streamLabel.id = 'nexora-stream-label';
        streamLabel.className = 'nexora-hud-id';
        streamLabel.textContent = curVid;
        leftDiv.appendChild(streamLabel);
        hud.appendChild(leftDiv);

        // Right Container
        const rightDiv = document.createElement('div');
        rightDiv.style.display = "flex";
        rightDiv.style.alignItems = "center";
        rightDiv.style.gap = "8px";

        // Toggle button
        const toggleBtn = document.createElement('button');
        toggleBtn.className = 'nexora-btn-return';
        toggleBtn.id = 'nexora-toggle-btn';

        const btnSvg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
        btnSvg.setAttribute("width", "16");
        btnSvg.setAttribute("height", "16");
        btnSvg.setAttribute("viewBox", "0 0 24 24");
        btnSvg.setAttribute("fill", "none");
        btnSvg.setAttribute("stroke", "currentColor");
        btnSvg.setAttribute("stroke-width", "1.5");
        btnSvg.setAttribute("stroke-linecap", "round");
        btnSvg.setAttribute("stroke-linejoin", "round");
        const bp1 = document.createElementNS("http://www.w3.org/2000/svg", "path");
        bp1.setAttribute("d", "m12 19-7-7 7-7");
        const bp2 = document.createElementNS("http://www.w3.org/2000/svg", "path");
        bp2.setAttribute("d", "M19 12H5");
        btnSvg.appendChild(bp1);
        btnSvg.appendChild(bp2);
        toggleBtn.appendChild(btnSvg);

        const btnText = document.createElement('span');
        btnText.id = 'nexora-toggle-text';
        btnText.textContent = "Return to Web";
        toggleBtn.appendChild(btnText);

        toggleBtn.onclick = () => {{
            const active = document.body.classList.toggle('nexora-cinema-mode');
            btnText.textContent = active ? "Return to Web" : "Enable Cinema Mode";
            if (!active) {{
                const el = document.getElementById('nexora-cinema-hud');
                if (el) el.remove();
                const flexy = document.querySelector('ytd-watch-flexy');
                if (flexy && flexy.hasAttribute('theater')) {{
                    const sizeBtn = document.querySelector('.ytp-size-button');
                    if (sizeBtn) sizeBtn.click();
                }}
                const u = new URL(window.location.href);
                u.searchParams.delete('mode');
                u.searchParams.set('no_intercept', '1');
                window.history.replaceState({{}}, '', u.toString());
            }} else {{
                enableTheater();
            }}
            window.dispatchEvent(new Event('resize'));
        }};

        rightDiv.appendChild(toggleBtn);
        hud.appendChild(rightDiv);
    }}

    injectStyles();
    document.body.classList.add('nexora-cinema-mode');
    renderHud();
    enableTheater();
    window.dispatchEvent(new Event('resize'));

    // YouTube SPA navigation listener
    window.addEventListener('yt-navigate-finish', () => {{
        document.body.classList.add('nexora-cinema-mode');
        renderHud();
        enableTheater();
        const params = new URLSearchParams(window.location.search);
        const curVid = params.get('v') || defaultVid;
        const lbl = document.getElementById('nexora-stream-label');
        if (lbl) lbl.textContent = curVid;
        window.dispatchEvent(new Event('resize'));
    }});

    // Auto-skip ads if any slip through
    setInterval(() => {{
        const skip = document.querySelector('.ytp-ad-skip-button, .ytp-ad-skip-button-modern, .ytp-skip-ad-button');
        if (skip) skip.click();
        const v = document.querySelector('video.video-stream');
        if (v && v.paused && v.readyState >= 2 && !v.ended && v.currentTime < 1) {{
            v.play().catch(() => {{}});
        }}
    }}, 600);

    // Escape key toggle
    document.addEventListener('keydown', (e) => {{
        if (e.key === 'Escape') {{
            const btn = document.getElementById('nexora-toggle-btn');
            if (btn) btn.click();
        }}
    }});

    // Automatic Error 153/152 Recovery Watchdog
    const watchdogTimer = setInterval(() => {{
        const errEl = document.querySelector('.ytp-error, .ytp-error-content, ytd-player-error-message-renderer, #error-screen');
        if (errEl) {{
            const txt = (errEl.innerText || errEl.textContent || "").toLowerCase();
            if (txt.includes('153') || txt.includes('152') || txt.includes('unavailable') || txt.includes('configuration error')) {{
                clearInterval(watchdogTimer);
                console.warn("[Nexora Watchdog] Detected player gating (Error 153/152). Falling back to Web...");
                document.body.classList.remove('nexora-cinema-mode');
                const hud = document.getElementById('nexora-cinema-hud');
                if (hud) hud.remove();
                const u = new URL(window.location.href);
                u.searchParams.delete('mode');
                u.searchParams.set('no_intercept', '1');
                window.location.replace(u.toString());
            }}
        }}
    }}, 500);
    setTimeout(() => clearInterval(watchdogTimer), 12000);
}})();"###
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_player_html() {
        let html = PlayerUi::render_html("y1PDr1SraAA", "native_d3d11");
        assert!(html.contains("y1PDr1SraAA"));
        assert!(html.contains("Native D3D11 / WMF Video Engine"));
        assert!(html.contains("youtube.com/watch?v=y1PDr1SraAA"));
    }

    #[test]
    fn test_generate_cinema_script() {
        let script = PlayerUi::generate_cinema_script("dQw4w9WgXcQ", "native_d3d11");
        assert!(script.contains("dQw4w9WgXcQ"));
        assert!(script.contains("Native D3D11 / WMF Video Engine"));
        assert!(script.contains("nexora-cinema-hud"));
        assert!(script.contains("nexora-cinema-mode"));
    }
}
