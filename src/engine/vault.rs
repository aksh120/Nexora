use super::*;
impl WebViewEngine {
    pub(crate) unsafe fn active_profile(&self) -> Option<ICoreWebView2Profile> {
        let id = self.active_tab_id()?;
        let page = self.tab_views.try_borrow().ok()?.get(&id)?.webview.clone();
        page.cast::<ICoreWebView2_13>().ok()?.Profile().ok()
    }
}
pub(crate) unsafe fn clear(profile: &ICoreWebView2Profile6, passwords: bool) -> bool {
    let kind = if passwords {
        COREWEBVIEW2_BROWSING_DATA_KINDS_PASSWORD_AUTOSAVE
    } else {
        COREWEBVIEW2_BROWSING_DATA_KINDS_GENERAL_AUTOFILL
    };
    let (tx, rx) = channel();
    let done = ClearBrowsingDataCompletedHandler::create(Box::new(move |result| {
        let _ = tx.send(result.is_ok());
        Ok(())
    }));
    profile.ClearBrowsingData(kind, &done).is_ok() && wait_with_pump(rx).unwrap_or(false)
}
pub(crate) unsafe fn flags(profile: &ICoreWebView2Profile6) -> Option<(bool, bool)> {
    let mut save = BOOL(0);
    let mut forms = BOOL(0);
    profile.IsPasswordAutosaveEnabled(&mut save).ok()?;
    profile.IsGeneralAutofillEnabled(&mut forms).ok()?;
    Some((save.as_bool(), forms.as_bool()))
}
#[cfg(test)]
pub(crate) unsafe fn exercise_profile(engine: &WebViewEngine) {
    let profile = engine
        .active_profile()
        .unwrap()
        .cast::<ICoreWebView2Profile6>()
        .unwrap();
    let (a, b) = flags(&profile).unwrap();
    profile.SetIsPasswordAutosaveEnabled(!a).unwrap();
    profile.SetIsGeneralAutofillEnabled(!b).unwrap();
    assert_eq!(flags(&profile), Some((!a, !b)));
    profile.SetIsPasswordAutosaveEnabled(a).unwrap();
    profile.SetIsGeneralAutofillEnabled(b).unwrap();
    assert!(clear(&profile, true));
    assert!(clear(&profile, false));
}
impl WebViewEngine {
    pub(crate) unsafe fn cookies_for(
        &self,
        addr: &str,
    ) -> Option<(
        ICoreWebView2CookieManager,
        Vec<(String, ICoreWebView2Cookie)>,
    )> {
        let id = self.active_tab_id()?;
        let page = self.tab_views.try_borrow().ok()?.get(&id)?.webview.clone();
        let mgr = page.cast::<ICoreWebView2_2>().ok()?.CookieManager().ok()?;
        let (tx, rx) = channel();
        let done = GetCookiesCompletedHandler::create(Box::new(move |status, data| {
            let _ = tx.send(if status.is_ok() { data } else { None });
            Ok(())
        }));
        mgr.GetCookies(&windows::core::HSTRING::from(addr), &done)
            .ok()?;
        let list = wait_with_pump(rx).ok()??;
        let mut count = 0;
        list.Count(&mut count).ok()?;
        let mut entries = Vec::new();
        for i in 0..count {
            let cookie = list.GetValueAtIndex(i).ok()?;
            let mut n = PWSTR::null();
            cookie.Name(&mut n).ok()?;
            let name = take_pwstr(n);
            let mut d = PWSTR::null();
            cookie.Domain(&mut d).ok()?;
            let domain = take_pwstr(d);
            let mut secure = BOOL(0);
            let _ = cookie.IsSecure(&mut secure);
            let mut http = BOOL(0);
            let _ = cookie.IsHttpOnly(&mut http);
            entries.push((
                format!(
                    "{} · {}{}{}",
                    name.chars().take(44).collect::<String>(),
                    domain,
                    if secure.as_bool() { " · Secure" } else { "" },
                    if http.as_bool() { " · HTTP only" } else { "" }
                ),
                cookie,
            ));
        }
        Some((mgr, entries))
    }
}
pub(crate) fn generate() -> Option<String> {
    use aes_gcm::aead::{rand_core::RngCore, OsRng};
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!-";
    for _ in 0..32 {
        let mut bytes = [0; 24];
        OsRng.try_fill_bytes(&mut bytes).ok()?;
        let text: String = bytes
            .into_iter()
            .map(|n| LETTERS[(n & 63) as usize] as char)
            .collect();
        if text.bytes().any(|b| b.is_ascii_digit())
            && text.contains(['!', '-'])
            && text.bytes().any(|b| b.is_ascii_uppercase())
            && text.bytes().any(|b| b.is_ascii_lowercase())
        {
            return Some(text);
        }
    }
    None
}
#[test]
fn password_shape() {
    let generated = generate().unwrap();
    assert_eq!(generated.len(), 24);
    assert!(generated.contains(['!', '-']));
}
