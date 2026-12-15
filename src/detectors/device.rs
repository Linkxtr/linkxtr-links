//! In-memory User-Agent parser (`LightweightAgentDetector`) matching `SPEC.md` Section 5.2.

use std::sync::LazyLock;

use regex::Regex;

use crate::enums::DeviceType;
use crate::models::ClientDeviceProfile;

static BOT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(bot|crawler|spider|slurp|facebookexternalhit|twitterbot|slackbot|whatsapp|telegrambot|curl|wget|python|guzzle)")
        .expect("valid bot regex")
});

static TABLET_SIMPLE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(ipad|tablet|kindle|playbook|silk)").expect("valid regex"));

static MOBILE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(mobile|iphone|ipod|android.*mobile|blackberry|bb10|windows phone|opera mini|iemobile)")
        .expect("valid mobile regex")
});

static WIN10_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)windows nt 10").expect("valid regex"));
static WIN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)windows nt").expect("valid regex"));
static IOS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(iphone|ipad|ipod)").expect("valid regex"));
static ANDROID_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)android").expect("valid regex"));
static MACOS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(macintosh|mac os x)").expect("valid regex"));
static CROS_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)cros").expect("valid regex"));
static LINUX_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)linux").expect("valid regex"));

static EDGE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)edg").expect("valid regex"));
static OPERA_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(opr|opera)").expect("valid regex"));
static CHROME_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(chrome|crios)").expect("valid regex"));
static FIREFOX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(firefox|fxios)").expect("valid regex"));
static SAFARI_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)safari").expect("valid regex"));

/// Contract for parsing a raw HTTP `User-Agent` header into a [`ClientDeviceProfile`].
pub trait DeviceDetector: Send + Sync {
    /// Classifies `user_agent` into device type, OS, browser, and robot status.
    fn detect(&self, user_agent: &str) -> ClientDeviceProfile;
}

/// Fast zero-dependency-DB User-Agent detector matching `laravel-links` heuristics.
#[derive(Debug, Default, Clone, Copy)]
pub struct LightweightAgentDetector;

impl DeviceDetector for LightweightAgentDetector {
    fn detect(&self, user_agent: &str) -> ClientDeviceProfile {
        if user_agent.is_empty() {
            return ClientDeviceProfile {
                device_type: DeviceType::Other,
                os: None,
                browser: None,
                is_robot: false,
            };
        }

        if BOT_RE.is_match(user_agent) {
            return ClientDeviceProfile {
                device_type: DeviceType::Bot,
                os: None,
                browser: None,
                is_robot: true,
            };
        }

        ClientDeviceProfile {
            device_type: detect_device_type(user_agent),
            os: detect_os(user_agent).map(str::to_owned),
            browser: detect_browser(user_agent).map(str::to_owned),
            is_robot: false,
        }
    }
}

fn detect_device_type(ua: &str) -> DeviceType {
    if is_tablet(ua) {
        return DeviceType::Tablet;
    }
    if MOBILE_RE.is_match(ua) {
        return DeviceType::Mobile;
    }
    DeviceType::Desktop
}

fn is_tablet(ua: &str) -> bool {
    if TABLET_SIMPLE_RE.is_match(ua) {
        return true;
    }

    let lower = ua.to_ascii_lowercase();
    // Matches `android(?!.*mobile)` without lookahead.
    if let Some(android_idx) = lower.find("android")
        && !lower[android_idx..].contains("mobile")
    {
        return true;
    }

    // Matches `windows(?!.*phone)(.*touch)` without lookahead.
    if let Some(win_idx) = lower.find("windows") {
        let rest = &lower[win_idx..];
        if !rest.contains("phone") && rest.contains("touch") {
            return true;
        }
    }

    false
}

fn detect_os(ua: &str) -> Option<&'static str> {
    if WIN10_RE.is_match(ua) {
        Some("Windows 10/11")
    } else if WIN_RE.is_match(ua) {
        Some("Windows")
    } else if IOS_RE.is_match(ua) {
        Some("iOS")
    } else if ANDROID_RE.is_match(ua) {
        Some("Android")
    } else if MACOS_RE.is_match(ua) {
        Some("macOS")
    } else if CROS_RE.is_match(ua) {
        Some("ChromeOS")
    } else if LINUX_RE.is_match(ua) {
        Some("Linux")
    } else {
        None
    }
}

fn detect_browser(ua: &str) -> Option<&'static str> {
    if EDGE_RE.is_match(ua) {
        Some("Edge")
    } else if OPERA_RE.is_match(ua) {
        Some("Opera")
    } else if CHROME_RE.is_match(ua) {
        Some("Chrome")
    } else if FIREFOX_RE.is_match(ua) {
        Some("Firefox")
    } else if SAFARI_RE.is_match(ua) {
        Some("Safari")
    } else {
        None
    }
}
