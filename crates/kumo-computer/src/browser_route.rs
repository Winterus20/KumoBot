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

/// Window classes that host a standalone Chromium/Firefox browser window.
///
/// Chromium, Edge, Brave, Opera and Vivaldi report `Chrome_WidgetWin_1` /
/// `Chrome_WidgetWin_0`; Firefox reports `MozillaWindowClass`.
const BROWSER_CLASSES: &[&str] = &[
    "chrome_widgetwin_1",
    "chrome_widgetwin_0",
    "chromium",
    "mozillawindowclass",
    "mozillawindowclass0",
    "mozilla:windowclass",
];

/// Known Electron/CEF desktop app title hints that must stay on the desktop
/// path even when they report `Chrome_WidgetWin_1`.
const ELECTRON_MULTIWORD_HINTS: &[&str] = &["visual studio code", "microsoft teams"];

const ELECTRON_APP_NAMES: &[&str] = &[
    "discord",
    "slack",
    "spotify",
    "obsidian",
    "postman",
    "cursor",
];

fn is_electron_app_title(folded_title: &str) -> bool {
    if folded_title.is_empty() {
        return false;
    }
    if ELECTRON_MULTIWORD_HINTS
        .iter()
        .any(|hint| folded_title.contains(hint))
    {
        return true;
    }
    ELECTRON_APP_NAMES.iter().any(|app| {
        folded_title == *app
            || folded_title.ends_with(&format!(" - {app}"))
            || folded_title.ends_with(&format!(" | {app}"))
            || folded_title.ends_with(&format!(" — {app}"))
            || folded_title.starts_with(&format!("{app} - "))
            || folded_title.starts_with(&format!("{app} | "))
            || folded_title.starts_with(&format!("{app} — "))
    })
}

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
    if let Some(title) = title {
        let key = Key::new(title).ascii;
        if BROWSER_TITLE_HINTS.iter().any(|hint| key.contains(hint)) {
            return true;
        }
        if is_electron_app_title(&key) {
            return false;
        }
    }
    if let Some(class_name) = class_name {
        let key = Key::new(class_name).ascii;
        if BROWSER_CLASSES.iter().any(|known| known == &key) {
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
        ] {
            assert!(is_browser_window(Some(class), None), "{class} is a browser");
        }
        for class in [
            "Notepad",
            "KumoComputerOverlay",
            "ApplicationFrameWindow",
            "Electron",
            "Chrome_WidgetWin_1_1",
            "Chrome_WidgetWin_1_Electron",
        ] {
            assert!(!is_browser_window(Some(class), None), "{class} is not a browser");
        }
    }

    #[test]
    fn electron_desktop_apps_stay_on_desktop_even_with_chromium_class() {
        for title in [
            "main.rs - KumoBot - Visual Studio Code",
            "Discord",
            "#general | Discord",
            "Slack | Engineering",
            "general - Workspace - Slack",
            "Microsoft Teams",
        ] {
            assert!(
                !is_browser_window(Some("Chrome_WidgetWin_1"), Some(title)),
                "{title} must not match Playwright routing"
            );
            assert_eq!(
                route_target(Some("Chrome_WidgetWin_1"), Some(title), Some("browser-7")),
                RouteTarget::Desktop
            );
        }

        // Web apps inside a real browser retain the browser hint in the title.
        assert!(is_browser_window(
            Some("Chrome_WidgetWin_1"),
            Some("Discord - Google Chrome")
        ));
        assert!(is_browser_window(
            Some("Chrome_WidgetWin_1"),
            Some("Slack - Microsoft Edge")
        ));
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
