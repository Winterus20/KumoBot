//! Browser routing: when the active window is a browser, drive it through the
//! `browser-` Playwright/CDP surface instead of the desktop UIA tree.
//!
//! Two independent conditions must hold before a step is routed to the
//! browser: the target window has to **look like a browser**, and the bot
//! actually has a `browser-` MCP server attached. Either one missing means the
//! desktop path stays authoritative — a browser-looking window with no
//! Playwright server must never be assumed to have one.

use crate::normalize::Key;

/// Where one step should be delivered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteTarget {
    /// The `browser-` MCP server that owns this browser session.
    Browser { server_id: String },
    /// The desktop UIA driver.
    Desktop,
}

/// Window classes that host a Chromium/Firefox/Electron web view.
///
/// Chromium, Edge, Brave, Opera, Vivaldi and Electron applications all report
/// `Chrome_WidgetWin_1`; Firefox reports `MozillaWindowClass`.
const BROWSER_CLASSES: &[&str] = &[
    "chrome_widgetwin_1",
    "chrome_widgetwin_0",
    "chromium",
    "mozillawindowclass",
    "mozillawindowclass0",
    "mozilla:windowclass",
    "electron",
];

/// Title fragments that only a browser window carries.
const BROWSER_TITLE_HINTS: &[&str] = &[
    "google chrome",
    "microsoft edge",
    "mozilla firefox",
    "chromium",
    "brave browser",
    "opera browser",
    "vivaldi",
    "yandex browser",
    " - chrome",
    " - edge",
    " - firefox",
    " - opera",
];

/// True when the window class or title identifies a browser window.
pub fn is_browser_window(class_name: Option<&str>, title: Option<&str>) -> bool {
    if let Some(class_name) = class_name {
        let key = Key::new(class_name).ascii;
        if BROWSER_CLASSES.iter().any(|known| known == &key) {
            return true;
        }
        // Some shells suffix the class (`Chrome_WidgetWin_1_1`); match the
        // known class as a prefix of the compacted name instead of guessing.
        let compact = key.replace('_', "");
        if BROWSER_CLASSES.iter().any(|known| {
            let known_compact = known.replace('_', "");
            compact.starts_with(&known_compact)
        }) {
            return true;
        }
    }
    if let Some(title) = title {
        let key = Key::new(title).ascii;
        if BROWSER_TITLE_HINTS.iter().any(|hint| key.contains(hint)) {
            return true;
        }
    }
    false
}

/// Route one step: the browser only when the window is a browser **and** a
/// `browser-` server is attached.
pub fn route_target(
    class_name: Option<&str>,
    title: Option<&str>,
    browser_server: Option<&str>,
) -> RouteTarget {
    let browser_window = is_browser_window(class_name, title);
    let server = browser_server
        .map(str::trim)
        .filter(|server| !server.is_empty())
        .filter(|server| server.starts_with("browser-"));
    match (browser_window, server) {
        (true, Some(server)) => RouteTarget::Browser {
            server_id: server.to_string(),
        },
        _ => RouteTarget::Desktop,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chromium_family_classes_are_browsers() {
        for class in [
            "Chrome_WidgetWin_1",
            "Chrome_WidgetWin_0",
            "Chromium",
            "MozillaWindowClass",
            "CHROME_WidgetWin_1",
            "Electron",
        ] {
            assert!(is_browser_window(Some(class), None), "{class} is a browser");
        }
        for class in ["Notepad", "KumoComputerOverlay", "ApplicationFrameWindow"] {
            assert!(!is_browser_window(Some(class), None), "{class} is not a browser");
        }
    }

    #[test]
    fn titles_identify_browsers_when_the_class_is_generic() {
        assert!(is_browser_window(None, Some("Docs — Google Chrome")));
        assert!(is_browser_window(None, Some("PR #42 · Brave Browser")));
        assert!(is_browser_window(Some("AppWindow"), Some("Settings - Microsoft Edge")));
        assert!(!is_browser_window(Some("AppWindow"), Some("Toplantı notları")));
        assert!(
            !is_browser_window(None, Some("Operasyon planı")),
            "a title that merely contains `opera` is not a browser"
        );
        assert!(!is_browser_window(None, None));
    }

    #[test]
    fn routing_needs_both_a_browser_window_and_a_browser_server() {
        assert_eq!(
            route_target(Some("Chrome_WidgetWin_1"), Some("Docs"), Some("browser-7")),
            RouteTarget::Browser {
                server_id: "browser-7".to_string()
            }
        );
        assert_eq!(
            route_target(Some("Chrome_WidgetWin_1"), Some("Docs"), None),
            RouteTarget::Desktop,
            "a browser window with no Playwright server stays on the desktop path"
        );
        assert_eq!(
            route_target(Some("Chrome_WidgetWin_1"), Some("Docs"), Some("computer-2")),
            RouteTarget::Desktop,
            "only a `browser-` server may receive browser routing"
        );
        assert_eq!(
            route_target(Some("Notepad"), Some("Notes"), Some("browser-7")),
            RouteTarget::Desktop,
            "a non-browser window is never routed to Playwright"
        );
        assert_eq!(
            route_target(None, None, Some("  ")),
            RouteTarget::Desktop
        );
    }
}
