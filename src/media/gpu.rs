#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GpuVendor {
    Nvidia,
    Amd,
    Intel,
    Unknown(String),
}

#[derive(Debug, Clone)]
pub struct GpuCapabilities {
    pub adapter_name: String,
    pub vendor: GpuVendor,
    pub hardware_accel_enabled: bool,
}

impl GpuCapabilities {
    pub fn detect(hardware_accel_config: bool) -> Self {
        // Query system video controller details or detect via Windows API
        let name = Self::query_primary_adapter();
        let vendor = Self::classify_vendor(&name);

        Self {
            adapter_name: name,
            vendor,
            hardware_accel_enabled: hardware_accel_config,
        }
    }

    pub fn build_browser_switches(&self) -> Vec<&'static str> { Self::switches(self.hardware_accel_enabled) }
    pub fn switches(enabled:bool) -> Vec<&'static str> {
        let mut switches=vec![
            "--disable-features=Translate,OptimizationHints,MediaRouter",
            "--disable-background-networking",
            "--disable-sync",
            "--disable-breakpad",
            "--disable-component-update",
            "--disable-domain-reliability",
            "--no-pings",
        ];
        if enabled {
            switches.extend(["--enable-gpu-rasterization","--enable-accelerated-video-decode"]);
        } else {
            switches.extend(["--disable-gpu","--disable-gpu-compositing","--disable-gpu-rasterization","--disable-accelerated-video-decode"]);
        }
        switches
    }

    fn classify_vendor(name: &str) -> GpuVendor {
        let lower = name.to_lowercase();
        if lower.contains("nvidia") || lower.contains("geforce") {
            GpuVendor::Nvidia
        } else if lower.contains("amd") || lower.contains("radeon") {
            GpuVendor::Amd
        } else if lower.contains("intel") || lower.contains("uhd") || lower.contains("iris") {
            GpuVendor::Intel
        } else {
            GpuVendor::Unknown(name.to_string())
        }
    }

    fn query_primary_adapter() -> String {
        use windows::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW, DISPLAY_DEVICE_PRIMARY_DEVICE};
        let mut device = DISPLAY_DEVICEW::default();
        device.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
        for index in 0..32 {
            if !unsafe { EnumDisplayDevicesW(None,index,&mut device,0) }.as_bool() { break; }
            if device.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE != 0 {
                let end = device.DeviceString.iter().position(|c| *c == 0).unwrap_or(device.DeviceString.len());
                if end > 0 { return String::from_utf16_lossy(&device.DeviceString[..end]); }
            }
        }
        "Unknown".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gpu_capabilities_switches() {
        let caps = GpuCapabilities::detect(true);
        let switches = caps.build_browser_switches();
        assert!(switches.iter().any(|s| s.contains("enable-accelerated-video-decode")));
        assert!(switches.iter().any(|s| s.contains("enable-gpu-rasterization")));

        // Test software fallback
        let disabled_caps = GpuCapabilities::detect(false);
        let sw_switches = disabled_caps.build_browser_switches();
        assert!(sw_switches.contains(&"--disable-gpu"));
        assert!(sw_switches.contains(&"--no-pings"));
        assert!(!sw_switches.contains(&"--enable-accelerated-video-decode"));
    }

    #[test]
    fn test_vendor_classification() {
        assert_eq!(GpuCapabilities::classify_vendor("NVIDIA GeForce GT 730"), GpuVendor::Nvidia);
        assert_eq!(GpuCapabilities::classify_vendor("AMD Radeon RX 580"), GpuVendor::Amd);
        assert_eq!(GpuCapabilities::classify_vendor("Intel(R) HD Graphics 4000"), GpuVendor::Intel);
    }
}

