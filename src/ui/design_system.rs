//! Nexora Unified Design System
//!
//! Graphite neutral ramp with a single restrained crimson accent,
//! 4px spacing scale, nested radii, and targeted ease-out transitions.

use crate::app::application::ApplicationPaths;
use crate::app::config::{NexoraConfig, ThemeMode as ConfigThemeMode};
use crate::ui::theme::{ThemeMode, ThemePalette};

pub struct DesignTokens;

impl DesignTokens {
    /// Resolves whether dark mode is active for a given configuration theme mode.
    pub fn is_dark_for_theme(mode: ConfigThemeMode) -> bool {
        let mapped = match mode {
            ConfigThemeMode::Dark => ThemeMode::Dark,
            ConfigThemeMode::Light => ThemeMode::Light,
            ConfigThemeMode::System => ThemeMode::System,
        };
        ThemePalette::from_mode(mapped).is_dark
    }

    /// Resolves whether dark mode is currently active according to user configuration.
    pub fn current_is_dark() -> bool {
        if let Ok(paths) = ApplicationPaths::resolve() {
            let cfg = NexoraConfig::load_or_default(&paths.app_data_dir);
            return Self::is_dark_for_theme(cfg.theme);
        }
        true
    }

    /// Returns the core CSS rules and custom properties for the shared design system.
    pub fn shared_css(is_dark: bool) -> String {
        let (
            bg_deep,
            bg_base,
            bg_surface,
            bg_card,
            bg_card_hover,
            border,
            border_subtle,
            border_strong,
            text_primary,
            text_secondary,
            text_muted,
            accent,
            accent_hover,
            accent_dim,
            input_bg,
            hover_bg,
            success,
            success_dim,
            warning,
            warning_dim,
            error,
            error_dim,
            btn_highlight,
        ) = if is_dark {
            (
                "#0E1116", // Deepest surface (sidebars, sticky headers)
                "#14181F", // Page background
                "#1D232D", // Card / panel surface
                "#1D232D", // Card surface
                "#263958", // Raised / hover / active row
                "rgba(237, 237, 237, 0.08)",
                "rgba(237, 237, 237, 0.05)",
                "rgba(237, 237, 237, 0.16)",
                "#F2F5FB", // Primary text
                "#ABB6CA", // Secondary text
                "#98A6BE", // Muted text & icons
                "#E11D48", // Primary crimson accent
                "#BE123C", // Darker crimson hover (4.5:1+ contrast with #FFFFFF)
                "rgba(225, 29, 72, 0.12)",
                "#1D232D",
                "rgba(237, 237, 237, 0.05)",
                "#4CC38A",
                "rgba(76, 195, 138, 0.12)",
                "#E5A93C",
                "rgba(229, 169, 60, 0.12)",
                "#E5484D",
                "rgba(229, 72, 77, 0.12)",
                "inset 0 1px 0 rgba(255, 255, 255, 0.12)",
            )
        } else {
            (
                "#F4F4F5",
                "#FAFAFA",
                "#FFFFFF",
                "#FFFFFF",
                "#F4F4F5",
                "rgba(23, 23, 23, 0.08)",
                "rgba(23, 23, 23, 0.05)",
                "rgba(23, 23, 23, 0.16)",
                "#172238",
                "#506079",
                "#596B85",
                "#E11D48",
                "#BE123C",
                "rgba(225, 29, 72, 0.08)",
                "#FFFFFF",
                "rgba(23, 23, 23, 0.04)",
                "#16A34A",
                "rgba(22, 163, 74, 0.10)",
                "#D97706",
                "rgba(217, 119, 6, 0.10)",
                "#DC2626",
                "rgba(220, 38, 38, 0.10)",
                "none",
            )
        };

        format!(
            r###"
        :root {{
            --bg-deep: {bg_deep};
            --bg-base: {bg_base};
            --bg-surface: {bg_surface};
            --bg-card: {bg_card};
            --bg-card-hover: {bg_card_hover};
            --border: {border};
            --border-subtle: {border_subtle};
            --border-strong: {border_strong};
            --text-primary: {text_primary};
            --text-secondary: {text_secondary};
            --text-muted: {text_muted};
            --accent: {accent};
            --accent-hover: {accent_hover};
            --accent-dim: {accent_dim};
            --input-bg: {input_bg};
            --hover-bg: {hover_bg};
            --success: {success};
            --success-dim: {success_dim};
            --warning: {warning};
            --warning-dim: {warning_dim};
            --error: {error};
            --error-dim: {error_dim};
            --btn-highlight: {btn_highlight};
            --radius-xs: 4px;
            --radius-sm: 6px;
            --radius-md: 8px;
            --radius-lg: 12px;
            --radius-panel: 16px;
            --ease-out: cubic-bezier(0.22, 1, 0.36, 1);
            --font-sans: "Segoe UI Variable Text", "Segoe UI", "Inter", -apple-system, BlinkMacSystemFont, sans-serif;
            --font-mono: "JetBrains Mono", "Cascadia Code", Consolas, monospace;
        }}

        * {{
            box-sizing: border-box;
            margin: 0;
            padding: 0;
        }}

        body {{
            background-color: var(--bg-base);
            color: var(--text-primary);
            font-family: var(--font-sans);
            font-size: 14px;
            font-weight: 400;
            line-height: 1.5;
            -webkit-font-smoothing: antialiased;
            text-rendering: optimizeLegibility;
            user-select: none;
        }}

        .num {{
            font-variant-numeric: tabular-nums;
        }}

        html {{ color-scheme: light dark; scrollbar-color: {text_muted} transparent; }}
        ::selection {{ color: white; background: #315cc6; }}
        button, input, textarea, select {{ font: inherit; }}
        button, a, [role="button"] {{ transition: background-color 120ms ease, color 120ms ease; }}
        :focus-visible {{
            outline: 2px solid var(--accent);
            outline-offset: 2px;
        }}

        :is(button, a, select, input, textarea, [tabindex]):focus-visible {{
            outline: 3px solid var(--accent) !important;
            outline-offset: 3px;
        }}
        @media (prefers-reduced-motion: reduce) {{
            *, *::before, *::after {{
                animation-duration: .01ms !important;
                animation-iteration-count: 1 !important;
                transition-duration: .01ms !important;
                scroll-behavior: auto !important;
            }}
        }}
        @media (forced-colors: active) {{
            :focus-visible {{ outline-color: Highlight !important; }}
            button, input, select, .toggle-slider {{ border: 1px solid ButtonText !important; }}
            .toggle input:checked + .toggle-slider {{ border: 3px solid Highlight !important; }}
        }}

        /* Buttons */
        .btn {{
            display: inline-flex;
            align-items: center;
            justify-content: center;
            gap: 8px;
            height: 36px;
            padding: 0 16px;
            font-size: 13px;
            font-weight: 500;
            font-family: var(--font-sans);
            border-radius: var(--radius-md);
            border: 1px solid var(--border);
            background: var(--bg-card-hover);
            color: var(--text-primary);
            cursor: pointer;
            transition: background-color 150ms var(--ease-out), border-color 150ms var(--ease-out), color 150ms var(--ease-out), transform 150ms var(--ease-out);
            text-decoration: none;
            white-space: nowrap;
        }}

        .btn:hover {{
            background: var(--hover-bg);
            border-color: var(--border-strong);
        }}

        .btn:active {{
            transform: scale(0.98);
        }}

        .btn-primary {{
            background: var(--accent);
            border-color: var(--accent);
            color: #FFFFFF;
            box-shadow: var(--btn-highlight);
        }}

        .btn-primary:hover {{
            background: var(--accent-hover);
            border-color: var(--accent-hover);
        }}

        .btn-ghost {{
            background: transparent;
            border-color: transparent;
            color: var(--text-secondary);
        }}

        .btn-ghost:hover {{
            background: var(--hover-bg);
            color: var(--text-primary);
            border-color: transparent;
        }}

        .btn-danger {{
            background: var(--error-dim);
            border-color: var(--border);
            color: var(--error);
        }}

        .btn-danger:hover {{
            background: var(--error);
            border-color: var(--error);
            color: #FFFFFF;
        }}

        .btn-sm {{
            height: 32px;
            padding: 0 12px;
            font-size: 12px;
            border-radius: var(--radius-sm);
        }}

        .btn-icon {{
            padding: 0;
            width: 32px;
            height: 32px;
            border-radius: var(--radius-sm);
            display: inline-flex;
            align-items: center;
            justify-content: center;
            background: transparent;
            border: 1px solid transparent;
            color: var(--text-muted);
            cursor: pointer;
            transition: background-color 150ms var(--ease-out), color 150ms var(--ease-out), transform 150ms var(--ease-out);
        }}

        .btn-icon:hover {{
            background: var(--hover-bg);
            color: var(--text-primary);
        }}

        .btn-icon:active {{
            transform: scale(0.98);
        }}

        /* Text Inputs & Search */
        .input-text {{
            width: 100%;
            height: 36px;
            padding: 0 12px;
            font-size: 13px;
            font-family: var(--font-sans);
            background: var(--input-bg);
            color: var(--text-primary);
            border: 1px solid var(--border);
            border-radius: var(--radius-md);
            transition: border-color 150ms var(--ease-out);
        }}

        .input-text:focus {{
            outline: none;
            border-color: var(--accent);
        }}

        .input-text::placeholder {{
            color: var(--text-muted);
        }}

        /* Dropdown Select */
        .select-input {{
            height: 36px;
            padding: 0 32px 0 12px;
            font-size: 13px;
            font-family: var(--font-sans);
            background: var(--input-bg);
            color: var(--text-primary);
            border: 1px solid var(--border);
            border-radius: var(--radius-md);
            cursor: pointer;
            appearance: none;
            background-image: url("data:image/svg+xml;charset=UTF-8,%3csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%2385858B' stroke-width='1.5' stroke-linecap='round' stroke-linejoin='round'%3e%3cpolyline points='6 9 12 15 18 9'%3e%3c/polyline%3e%3c/svg%3e");
            background-repeat: no-repeat;
            background-position: right 10px center;
            background-size: 14px;
            transition: border-color 150ms var(--ease-out);
        }}

        .select-input:focus {{
            outline: none;
            border-color: var(--accent);
        }}

        /* Toggle Switch */
        .toggle {{
            position: relative;
            display: inline-block;
            width: 40px;
            height: 24px;
            cursor: pointer;
            flex-shrink: 0;
        }}

        .toggle input {{
            opacity: 0;
            width: 0;
            height: 0;
        }}

        .toggle-slider {{
            position: absolute;
            top: 0;
            left: 0;
            right: 0;
            bottom: 0;
            background-color: var(--bg-card-hover);
            border: 1px solid var(--border);
            border-radius: 12px;
            transition: background-color 160ms var(--ease-out), border-color 160ms var(--ease-out);
        }}

        .toggle-slider:before {{
            position: absolute;
            content: "";
            height: 16px;
            width: 16px;
            left: 3px;
            bottom: 3px;
            background-color: var(--text-secondary);
            border-radius: 8px;
            transition: transform 160ms var(--ease-out), background-color 160ms var(--ease-out);
        }}

        .toggle input:checked + .toggle-slider {{
            background-color: var(--accent);
            border-color: var(--accent);
        }}

        .toggle input:checked + .toggle-slider:before {{
            transform: translateX(16px);
            background-color: #FFFFFF;
        }}

        .toggle input:focus-visible + .toggle-slider {{
            outline: 2px solid var(--accent);
            outline-offset: 2px;
        }}

        /* Cards & List Rows */
        .card {{
            background: var(--bg-surface);
            border: 1px solid var(--border);
            border-radius: var(--radius-lg);
            padding: 20px 24px;
        }}

        .setting-row {{
            display: flex;
            align-items: center;
            justify-content: space-between;
            padding: 16px 0;
            border-bottom: 1px solid var(--border-subtle);
            gap: 24px;
        }}

        .setting-row:first-child {{
            padding-top: 0;
        }}

        .setting-row:last-child {{
            border-bottom: none;
            padding-bottom: 0;
        }}

        .setting-info {{
            display: flex;
            flex-direction: column;
            gap: 4px;
            flex: 1;
        }}

        .setting-title {{
            font-size: 14px;
            font-weight: 500;
            color: var(--text-primary);
        }}

        .setting-desc {{
            font-size: 13px;
            color: var(--text-muted);
            line-height: 1.45;
        }}

        /* Badges & Keycaps */
        .badge {{
            display: inline-flex;
            align-items: center;
            gap: 6px;
            font-size: 12px;
            font-weight: 400;
            font-variant-numeric: tabular-nums;
            padding: 4px 8px;
            border-radius: var(--radius-xs);
            background: var(--hover-bg);
            color: var(--text-secondary);
            border: 1px solid var(--border);
            white-space: nowrap;
        }}

        .badge-success {{
            color: var(--success);
            background: var(--success-dim);
            border-color: var(--border);
        }}

        .badge-warn,
        .badge-warning {{
            color: var(--warning);
            background: var(--warning-dim);
            border-color: var(--border);
        }}

        .badge-danger {{
            color: var(--error);
            background: var(--error-dim);
            border-color: var(--border);
        }}

        .kbd {{
            display: inline-flex;
            align-items: center;
            justify-content: center;
            height: 20px;
            padding: 0 6px;
            font-family: var(--font-mono);
            font-size: 11px;
            color: var(--text-secondary);
            background: var(--bg-card-hover);
            border: 1px solid var(--border);
            border-radius: var(--radius-xs);
        }}

        .toast {{
            position: fixed;
            bottom: 24px;
            right: 24px;
            background: var(--bg-card-hover);
            border: 1px solid var(--border-strong);
            color: var(--text-primary);
            padding: 12px 16px;
            border-radius: var(--radius-md);
            font-size: 13px;
            font-weight: 500;
            display: none;
            z-index: 1000;
        }}
            "###,
            bg_deep = bg_deep,
            bg_base = bg_base,
            bg_surface = bg_surface,
            bg_card = bg_card,
            bg_card_hover = bg_card_hover,
            border = border,
            border_subtle = border_subtle,
            border_strong = border_strong,
            text_primary = text_primary,
            text_secondary = text_secondary,
            text_muted = text_muted,
            accent = accent,
            accent_hover = accent_hover,
            accent_dim = accent_dim,
            input_bg = input_bg,
            hover_bg = hover_bg,
            success = success,
            success_dim = success_dim,
            warning = warning,
            warning_dim = warning_dim,
            error = error,
            error_dim = error_dim,
            btn_highlight = btn_highlight,
        )
    }
}
