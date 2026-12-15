use crate::types::{
    EnginePreference, FingerprintSpec, NoiseMode, Profile, ProfileId, ProxyConfig, ScreenSpec,
    TargetBrowser, TargetOs, WebGlSpec, WebRtcMode,
};
use chrono::Utc;
use uuid::Uuid;

impl FingerprintSpec {
    pub fn preset(browser: TargetBrowser, os: TargetOs, seed: u64) -> Self {
        let effective_os = match browser {
            TargetBrowser::Safari => TargetOs::MacOs,
            _ => os,
        };
        let (browser_version, user_agent, vendor, device_memory) =
            browser_identity(browser, effective_os);
        let platform = platform_for_os(effective_os).to_string();
        let screen = screen_for_os(effective_os, seed);
        let webgl = webgl_for_target(browser, effective_os, seed);
        let hardware_concurrency = [4u8, 8, 12, 16][(seed as usize) % 4];

        Self {
            target_browser: browser,
            target_os: effective_os,
            browser_version: browser_version.to_string(),
            user_agent,
            platform,
            vendor: vendor.to_string(),
            locale: "en-US".to_string(),
            accept_language: "en-US,en;q=0.9".to_string(),
            timezone: "America/New_York".to_string(),
            hardware_concurrency,
            device_memory,
            max_touch_points: 0,
            screen,
            webgl,
            webrtc: WebRtcMode::ProxyOnly,
            canvas_noise: NoiseMode::Deterministic,
            audio_noise: NoiseMode::Deterministic,
            noise_seed: seed,
        }
    }
}

impl Profile {
    pub fn new(name: impl Into<String>, browser: TargetBrowser, os: TargetOs) -> Self {
        let now = Utc::now().timestamp();
        let seed_bytes = *Uuid::new_v4().as_bytes();
        let seed = u64::from_le_bytes(seed_bytes[..8].try_into().unwrap_or([0; 8]));

        Self {
            id: ProfileId::new(),
            name: name.into().trim().to_string(),
            folder: None,
            tags: Vec::new(),
            notes: String::new(),
            engine: EnginePreference::Auto,
            proxy: ProxyConfig::direct(),
            fingerprint: FingerprintSpec::preset(browser, os, seed),
            created_at: now,
            updated_at: now,
            last_launched_at: None,
        }
    }
}

fn browser_identity(
    browser: TargetBrowser,
    os: TargetOs,
) -> (&'static str, String, &'static str, Option<u8>) {
    let os_token_chromium = match os {
        TargetOs::MacOs => "Macintosh; Intel Mac OS X 10_15_7",
        TargetOs::Windows => "Windows NT 10.0; Win64; x64",
        TargetOs::Linux => "X11; Linux x86_64",
    };

    match browser {
        TargetBrowser::Chrome => (
            "134.0.0.0",
            format!(
                "Mozilla/5.0 ({os_token_chromium}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36"
            ),
            "Google Inc.",
            Some(8),
        ),
        TargetBrowser::Edge => (
            "134.0.0.0",
            format!(
                "Mozilla/5.0 ({os_token_chromium}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36 Edg/134.0.0.0"
            ),
            "Google Inc.",
            Some(8),
        ),
        TargetBrowser::Safari => (
            "18.3",
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.3 Safari/605.1.15".to_string(),
            "Apple Computer, Inc.",
            None,
        ),
        TargetBrowser::Firefox => {
            let os_token_ff = match os {
                TargetOs::MacOs => "Macintosh; Intel Mac OS X 10.15",
                TargetOs::Windows => "Windows NT 10.0; Win64; x64",
                TargetOs::Linux => "X11; Linux x86_64",
            };
            (
                "135.0",
                format!(
                    "Mozilla/5.0 ({os_token_ff}; rv:135.0) Gecko/20100101 Firefox/135.0"
                ),
                "",
                None,
            )
        }
    }
}

fn platform_for_os(os: TargetOs) -> &'static str {
    match os {
        TargetOs::MacOs => "MacIntel",
        TargetOs::Windows => "Win32",
        TargetOs::Linux => "Linux x86_64",
    }
}

fn screen_for_os(os: TargetOs, seed: u64) -> ScreenSpec {
    let idx = ((seed >> 8) as usize) % 3;
    let (width, height, avail_width, avail_height, pixel_ratio) = match os {
        TargetOs::MacOs => match idx {
            0 => (1440, 900, 1440, 875, "2.0"),
            1 => (1512, 982, 1512, 944, "2.0"),
            _ => (1728, 1117, 1728, 1079, "2.0"),
        },
        TargetOs::Windows => match idx {
            0 => (1920, 1080, 1920, 1040, "1.0"),
            1 => (2560, 1440, 2560, 1400, "1.0"),
            _ => (1366, 768, 1366, 728, "1.0"),
        },
        TargetOs::Linux => match idx {
            0 => (1920, 1080, 1920, 1048, "1.0"),
            1 => (2560, 1440, 2560, 1408, "1.0"),
            _ => (1600, 900, 1600, 868, "1.0"),
        },
    };
    ScreenSpec {
        width,
        height,
        avail_width,
        avail_height,
        color_depth: 24,
        pixel_ratio: pixel_ratio.to_string(),
    }
}

fn webgl_for_target(browser: TargetBrowser, os: TargetOs, seed: u64) -> WebGlSpec {
    if browser == TargetBrowser::Safari {
        return WebGlSpec {
            vendor: "Apple Inc.".to_string(),
            renderer: "Apple GPU".to_string(),
        };
    }

    let idx = ((seed >> 16) as usize) % 2;
    if browser == TargetBrowser::Firefox {
        let (vendor, renderer) = match os {
            TargetOs::MacOs => (
                "Apple",
                if idx == 0 { "Apple M2" } else { "Apple M3" },
            ),
            TargetOs::Linux => (
                "Mesa",
                if idx == 0 {
                    "Mesa Intel(R) UHD Graphics 630 (CFL GT2)"
                } else {
                    "AMD Radeon RX 6600 (navi23, LLVM 17.0.6)"
                },
            ),
            TargetOs::Windows => {
                if idx == 0 {
                    (
                        "Google Inc. (NVIDIA)",
                        "ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 Direct3D11 vs_5_0 ps_5_0, D3D11)",
                    )
                } else {
                    (
                        "Google Inc. (Intel)",
                        "ANGLE (Intel, Intel(R) UHD Graphics 630 Direct3D11 vs_5_0 ps_5_0, D3D11)",
                    )
                }
            }
        };
        return WebGlSpec {
            vendor: vendor.to_string(),
            renderer: renderer.to_string(),
        };
    }

    let (vendor, renderer) = match os {
        TargetOs::MacOs => (
            "Google Inc. (Apple)",
            if idx == 0 {
                "ANGLE (Apple, ANGLE Metal Renderer: Apple M2, Unspecified Version)"
            } else {
                "ANGLE (Apple, ANGLE Metal Renderer: Apple M3, Unspecified Version)"
            },
        ),
        TargetOs::Windows => {
            if idx == 0 {
                (
                    "Google Inc. (NVIDIA)",
                    "ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 Direct3D11 vs_5_0 ps_5_0, D3D11)",
                )
            } else {
                (
                    "Google Inc. (Intel)",
                    "ANGLE (Intel, Intel(R) UHD Graphics 630 Direct3D11 vs_5_0 ps_5_0, D3D11)",
                )
            }
        }
        TargetOs::Linux => (
            "Google Inc. (Mesa)",
            if idx == 0 {
                "ANGLE (Mesa, Mesa Intel(R) UHD Graphics 630 (CFL GT2), OpenGL 4.6)"
            } else {
                "ANGLE (Mesa, AMD Radeon RX 6600 (navi23, LLVM 17.0.6), OpenGL 4.6)"
            },
        ),
    };

    WebGlSpec {
        vendor: vendor.to_string(),
        renderer: renderer.to_string(),
    }
}
