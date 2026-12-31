use windows::core::w;
use windows::Win32::Foundation::{BOOL, COLORREF, HWND};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
    REG_VALUE_TYPE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
    System,
}

#[inline]
pub const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub is_dark: bool,
    pub window_bg: COLORREF,
    pub tab_bar_bg: COLORREF,
    pub tab_active_bg: COLORREF,
    pub tab_inactive_bg: COLORREF,
    pub tab_hover_bg: COLORREF,
    pub tab_text_active: COLORREF,
    pub tab_text_inactive: COLORREF,
    pub toolbar_bg: COLORREF,
    pub omnibox_bg: COLORREF,
    pub omnibox_border: COLORREF,
    pub omnibox_text: COLORREF,
    pub button_hover_bg: COLORREF,
    pub accent_color: COLORREF,
    pub divider_color: COLORREF,
}

impl ThemePalette {
    pub fn dark() -> Self {
        Self {
            is_dark: true,
            window_bg: rgb(11,14,18),
            tab_bar_bg: rgb(15,18,24),
            tab_active_bg: rgb(36,42,54),
            tab_inactive_bg: rgb(15,18,24),
            tab_hover_bg: rgb(23,27,34),
            tab_text_active: rgb(237,240,245),
            tab_text_inactive: rgb(153,164,182),
            toolbar_bg: rgb(24,28,36),
            omnibox_bg: rgb(13,16,22),
            omnibox_border: rgb(53,61,76),
            omnibox_text: rgb(237,240,245),
            button_hover_bg: rgb(30,36,45),
            accent_color: rgb(134,176,255),
            divider_color: rgb(33,38,46),
        }
    }

    pub fn light() -> Self {
        Self {
            is_dark: false,
            window_bg: rgb(250, 250, 250),        // #FAFAFA Graphite Light base
            tab_bar_bg: rgb(244, 244, 245),       // #F4F4F5 Recessed tab strip / sidebar
            tab_active_bg: rgb(255, 255, 255),    // #FFFFFF Active surface
            tab_inactive_bg: rgb(244, 244, 245),  // #F4F4F5
            tab_hover_bg: rgb(228, 228, 231),     // #E4E4E7 Hover step
            tab_text_active: rgb(23, 23, 23),     // #171717 Primary text
            tab_text_inactive: rgb(115, 115, 115),// #737373 Muted text
            toolbar_bg: rgb(250, 250, 250),       // #FAFAFA Toolbar surface
            omnibox_bg: rgb(255, 255, 255),       // #FFFFFF Input surface
            omnibox_border: rgb(226, 226, 229),   // Quiet hairline
            omnibox_text: rgb(23, 23, 23),        // #171717 Primary text
            button_hover_bg: rgb(228, 228, 231),  // #E4E4E7
            accent_color: rgb(225, 29, 72),       // #E11D48 Crimson accent
            divider_color: rgb(228, 228, 231),    // Quiet hairline divider
        }
    }

    pub fn from_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
            ThemeMode::System => {
                if Self::detect_system_is_dark() {
                    Self::dark()
                } else {
                    Self::light()
                }
            }
        }
    }

    pub fn detect_system_is_dark() -> bool {
        unsafe {
            let mut hkey = HKEY::default();
            let subkey = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
            if RegOpenKeyExW(HKEY_CURRENT_USER, subkey, 0, KEY_READ, &mut hkey).is_ok() {
                let mut data: u32 = 0;
                let mut data_len = std::mem::size_of::<u32>() as u32;
                let mut val_type = REG_VALUE_TYPE::default();
                let status = RegQueryValueExW(
                    hkey,
                    w!("AppsUseLightTheme"),
                    None,
                    Some(&mut val_type),
                    Some(&mut data as *mut u32 as *mut u8),
                    Some(&mut data_len),
                );
                let _ = RegCloseKey(hkey);

                if status.is_ok() && val_type == REG_DWORD {
                    // AppsUseLightTheme == 0 means Dark Mode
                    return data == 0;
                }
            }
            // Default to dark mode for Nexora
            true
        }
    }

    pub fn apply_to_window(hwnd: HWND, is_dark: bool) {
        unsafe {
            // Older DWM versions ignore the Windows 11 corner preference.
            use windows::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE,DWMWCP_ROUND};
            let corner=DWMWCP_ROUND;
            let _=DwmSetWindowAttribute(hwnd,DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const _,std::mem::size_of_val(&corner) as u32);
            let dark_flag = BOOL(if is_dark { 1 } else { 0 });
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_flag as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_theme_palettes() {
        let dark = ThemePalette::dark();
        assert!(dark.is_dark);
        assert_eq!(dark.window_bg, rgb(11, 14, 18));
        assert_eq!(dark.tab_bar_bg,rgb(15,18,24));
        assert_eq!(dark.accent_color,rgb(134,176,255));
        assert_eq!(dark.tab_inactive_bg,dark.tab_bar_bg);
        assert_eq!(dark.toolbar_bg,rgb(24,28,36));
        assert_eq!(dark.tab_active_bg,rgb(36,42,54));
        assert_ne!(dark.tab_active_bg,dark.tab_inactive_bg);

        let light = ThemePalette::light();
        assert!(!light.is_dark);
        assert_ne!(light.window_bg.0, dark.window_bg.0);
    }

    #[test]
    fn test_system_theme_detection() {
        // Should execute safely without panic on Windows
        let is_dark = ThemePalette::detect_system_is_dark();
        log::info!("System is dark mode: {}", is_dark);
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub rail_width:i32,
    pub auto_hide:bool,
    pub palette: u8,
    pub hidden: u8,
    pub reverse: bool,
    pub compact: bool,
    pub comfortable: bool,
    pub centered:bool,
    pub corners:u8,
    pub accent:Option<[u8;3]>,
}
impl Appearance {
    pub fn apply(self, base: ThemePalette) -> ThemePalette {
        let mut p=self.preset(base);
        if let Some([r,g,b])=self.accent{p.accent_color=rgb(r,g,b);}
        p
    }
    fn preset(self, base: ThemePalette) -> ThemePalette {
        let mut p = match self.palette {
            0 => return base,
            5 => ThemePalette::light(),
            _ => ThemePalette::dark(),
        };
        let (bg, accent) = match self.palette {
            1 => (rgb(25, 20, 24), rgb(244, 63, 94)),
            2 => (rgb(12, 22, 43), rgb(119, 171, 255)),
            3 => (rgb(0, 0, 0), rgb(224, 228, 238)),
            4 => (rgb(28, 28, 30), rgb(186, 190, 198)),
            5 => (rgb(241, 247, 255), rgb(34, 86, 195)),
            6 => (rgb(12, 30, 25), rgb(107, 215, 163)),
            7 => (rgb(28, 20, 42), rgb(193, 150, 255)),
            _ => return base,
        };
        p.accent_color = accent;
        p.tab_bar_bg = bg;
        p.toolbar_bg = bg;
        p.tab_inactive_bg = bg;
        p.window_bg = bg;
        let mix = |v: u32| ((bg.0 >> v & 255u32) * 4u32 + (accent.0 >> v & 255u32)) / 5u32;
        p.tab_active_bg = rgb(mix(0) as u8, mix(8) as u8, mix(16) as u8);
        p.button_hover_bg = p.tab_active_bg;
        p
    }
}
