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
            window_bg: rgb(20, 20, 21),           // #141415 Graphite base
            tab_bar_bg: rgb(15, 15, 16),          // #0F0F10 Deepest graphite strip / sidebar
            tab_active_bg: rgb(25, 25, 27),       // #19191B Raised card surface
            tab_inactive_bg: rgb(15, 15, 16),     // #0F0F10
            tab_hover_bg: rgb(35, 35, 37),        // #232325 Graphite hover step
            tab_text_active: rgb(237, 237, 237),  // #EDEDED Primary text
            tab_text_inactive: rgb(133, 133, 139),// #85858B Muted graphite text
            toolbar_bg: rgb(20, 20, 21),          // #141415 Toolbar surface
            omnibox_bg: rgb(25, 25, 27),          // #19191B Input surface
            omnibox_border: rgb(42, 42, 46),      // Quiet 8% hairline equivalent
            omnibox_text: rgb(237, 237, 237),     // #EDEDED Primary text
            button_hover_bg: rgb(35, 35, 37),     // #232325
            accent_color: rgb(225, 29, 72),       // #E11D48 Crimson accent (selection & active mark)
            divider_color: rgb(40, 40, 44),       // Subtle hairline divider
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
        assert_eq!(dark.window_bg, rgb(20, 20, 21)); // Graphite Dark #141415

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
