//! Per-process WASAPI audio session mute + DOM media mute enforcement.
//!
//! Ensures Option 1 (Ultralight / Servo media child) and Option 2 (Servo) tabs
//! silence all audio reliably across page transitions, YouTube Shorts switches,
//! reloads, and background audio playback.

use windows::core::Interface;
use windows::Win32::Foundation::BOOL;
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};

fn collect_process_tree(root_pid: u32) -> Vec<u32> {
    let mut pids = vec![root_pid];
    unsafe {
        if let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut changed = true;
            while changed {
                changed = false;
                if Process32FirstW(snapshot, &mut entry).is_ok() {
                    loop {
                        if pids.contains(&entry.th32ParentProcessID)
                            && !pids.contains(&entry.th32ProcessID)
                        {
                            pids.push(entry.th32ProcessID);
                            changed = true;
                        }
                        if Process32NextW(snapshot, &mut entry).is_err() {
                            break;
                        }
                    }
                }
            }
            let _ = windows::Win32::Foundation::CloseHandle(snapshot);
        }
    }
    pids
}

/// Mutes or unmutes every WASAPI render audio session belonging to `target_pid`
/// or its descendant processes. Returns `true` if at least one matching session
/// was updated.
pub fn set_process_audio_muted(target_pid: u32, muted: bool) -> bool {
    if target_pid == 0 {
        return false;
    }
    let pids = collect_process_tree(target_pid);
    let mut updated = false;

    unsafe {
        let co_hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let did_init = co_hr.is_ok();

        let res: windows::core::Result<()> = (|| {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            let mgr: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
            let session_enum = mgr.GetSessionEnumerator()?;
            let count = session_enum.GetCount()?;

            for i in 0..count {
                if let Ok(ctrl) = session_enum.GetSession(i) {
                    if let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() {
                        if let Ok(pid) = ctrl2.GetProcessId() {
                            if pids.contains(&pid) {
                                if let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() {
                                    if vol.SetMute(BOOL::from(muted), std::ptr::null()).is_ok() {
                                        updated = true;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Ok(())
        })();

        if let Err(err) = res {
            log::debug!("[AudioMute] WASAPI session update skipped for PID {}: {}", target_pid, err);
        }

        if did_init {
            CoUninitialize();
        }
    }

    updated
}

/// Shared JS helper installed on Ultralight and Servo pages to enforce per-tab
/// `<video>` / `<audio>` / `AudioContext` muting across DOM mutations, Shorts
/// switches, and dynamic SPA navigations.
pub fn mute_js_snippet(muted: bool) -> String {
    format!(
        r#"(function(){{
  var m = {muted};
  window.__nexoraTabMuted = m;
  function applyMedia(el){{
    if(!el) return;
    try {{
      if (window.__nexoraTabMuted) {{
        if (!el.hasAttribute('data-nexora-prev-muted')) {{
          el.setAttribute('data-nexora-prev-muted', el.muted ? '1' : '0');
        }}
        el.muted = true;
      }} else {{
        var prev = el.getAttribute('data-nexora-prev-muted');
        if (prev !== null) {{
          el.muted = (prev === '1');
          el.removeAttribute('data-nexora-prev-muted');
        }}
      }}
    }} catch(_) {{}}
  }}
  function scan(){{
    try {{
      var els = document.querySelectorAll('video, audio');
      for (var i=0;i<els.length;i++) applyMedia(els[i]);
    }} catch(_) {{}}
  }}
  if (!window.__nexoraMuteHooked) {{
    window.__nexoraMuteHooked = true;
    try {{
      document.addEventListener('play', function(ev){{
        if (window.__nexoraTabMuted && ev && ev.target && (ev.target.tagName === 'VIDEO' || ev.target.tagName === 'AUDIO')) {{
          applyMedia(ev.target);
        }}
      }}, true);
      document.addEventListener('volumechange', function(ev){{
        if (window.__nexoraTabMuted && ev && ev.target && (ev.target.tagName === 'VIDEO' || ev.target.tagName === 'AUDIO') && !ev.target.muted) {{
          applyMedia(ev.target);
        }}
      }}, true);
      if (typeof MutationObserver !== 'undefined') {{
        var obs = new MutationObserver(function(records){{
          if (!window.__nexoraTabMuted) return;
          for (var record of records) for (var node of record.addedNodes) {{
            if (!node.matches) continue;
            if (node.matches('video,audio')) applyMedia(node);
            for (var child of node.querySelectorAll('video,audio')) applyMedia(child);
          }}
        }});
        var root = document.documentElement || document;
        if (root) obs.observe(root, {{ subtree: true, childList: true }});
      }}
    }} catch(_) {{}}
  }}
  scan();
}})();"#
    )
}

/// Measure the browser test process tree only, without changing endpoint volume.
#[cfg(test)]
pub(crate) fn test_peak() -> Option<(f32,bool)> {
    use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
    let pids = collect_process_tree(std::process::id());
    unsafe {
        let initialized = CoInitializeEx(None,COINIT_APARTMENTTHREADED).is_ok();
        let peak = (|| -> windows::core::Result<Option<(f32,bool)>> {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator,None,CLSCTX_ALL)?;
            let device = devices.GetDefaultAudioEndpoint(eRender,eMultimedia)?;
            let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL,None)?;
            let sessions = manager.GetSessionEnumerator()?;
            let mut peak: Option<f32> = None;
            let mut all_muted = true;
            for i in 0..sessions.GetCount()? {
                let Ok(session) = sessions.GetSession(i) else { continue };
                let Ok(ctrl) = session.cast::<IAudioSessionControl2>() else {continue};
                if !ctrl.GetProcessId().is_ok_and(|pid|pids.contains(&pid)) {continue;}
                if let Ok(meter) = session.cast::<IAudioMeterInformation>() {
                    let value = meter.GetPeakValue()?;
                    all_muted &= session.cast::<ISimpleAudioVolume>()?.GetMute()?.as_bool();
                    peak = Some(value.max(peak.unwrap_or_default()));
                }
            }
            Ok(peak.map(|v|(v,all_muted)))
        })();
        if initialized { CoUninitialize(); }
        peak.ok().flatten()
    }
}
