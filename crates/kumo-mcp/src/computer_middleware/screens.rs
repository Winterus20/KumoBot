//! `list_screens` synthetic: enumerate monitors via raw Win32
//! (`EnumDisplayMonitors` + `GetMonitorInfoW` + `GetDpiForMonitor` from
//! `shcore.dll`), following the hand-written extern pattern of
//! `win_focus.rs` (no `windows` crate). Non-Windows hosts get an honest
//! error payload instead of a fabricated geometry.

use serde_json::{json, Value};

#[cfg(any(windows, test))]
#[derive(Debug, Clone, Copy, PartialEq)]
struct ScreenInfo {
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    work_left: i32,
    work_top: i32,
    work_width: i32,
    work_height: i32,
    primary: bool,
    dpi: u32,
    scale_factor: f64,
}

#[cfg(any(windows, test))]
impl ScreenInfo {
    fn to_json(self) -> Value {
        json!({
            "left": self.left,
            "top": self.top,
            "width": self.width,
            "height": self.height,
            "work_left": self.work_left,
            "work_top": self.work_top,
            "work_width": self.work_width,
            "work_height": self.work_height,
            "primary": self.primary,
            "dpi": self.dpi,
            "scale_factor": self.scale_factor,
        })
    }
}

/// One summary line per screen plus the coordinate-space note. Pure
/// formatting, shared by the live enumeration and its tests.
#[cfg(any(windows, test))]
fn format_screens_text(screens: &[ScreenInfo]) -> String {
    let mut lines: Vec<String> = screens
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let primary = if s.primary { " primary" } else { "" };
            format!(
                "screen[{i}] {}x{} @ ({},{}) work={}x{}{} dpi={} scale={}",
                s.width,
                s.height,
                s.left,
                s.top,
                s.work_width,
                s.work_height,
                primary,
                s.dpi,
                s.scale_factor
            )
        })
        .collect();
    lines.push(
        "[coord] physical per-monitor-DPI-aware virtual-screen pixels (same space the driver reports); each screen's origin is its (left,top), so secondary screens can have negative coordinates"
            .to_string(),
    );
    lines.join("\n")
}

#[cfg(any(windows, test))]
fn screens_envelope(screens: Vec<ScreenInfo>) -> Value {
    let primary_index = screens.iter().position(|s| s.primary).unwrap_or(0);
    let count = screens.len();
    let text = format_screens_text(&screens);
    let screens_json: Vec<Value> = screens
        .into_iter()
        .enumerate()
        .map(|(i, s)| {
            let mut v = s.to_json();
            if let Some(obj) = v.as_object_mut() {
                obj.insert("index".to_string(), json!(i));
            }
            v
        })
        .collect();
    json!({
        "content": [{ "type": "text", "text": text }],
        "structuredContent": {
            "screens": screens_json,
            "primary_index": primary_index,
            "count": count,
        },
        "isError": false,
    })
}

fn screens_error_envelope(message: &str) -> Value {
    json!({
        "content": [{ "type": "text", "text": message }],
        "structuredContent": {
            "screens": [],
            "primary_index": 0,
            "count": 0,
            "error_code": "unsupported_platform",
        },
        "isError": true,
    })
}

#[cfg(windows)]
mod imp {
    use std::mem::size_of;
    use std::ptr::null_mut;

    use super::ScreenInfo;

    const MONITOR_DEFAULTTONULL: isize = 0;
    const MONITORINFOF_PRIMARY: u32 = 0x0000_0001;
    /// `MDT_EFFECTIVE_DPI`.
    const MDT_EFFECTIVE_DPI: i32 = 0;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct WinRect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct MonitorInfo {
        cb_size: u32,
        monitor: WinRect,
        work: WinRect,
        flags: u32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn EnumDisplayMonitors(
            hdc: isize,
            clip_rect: *const WinRect,
            enum_proc: unsafe extern "system" fn(isize, isize, *const WinRect, isize) -> i32,
            param: isize,
        ) -> i32;
        fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfo) -> i32;
        fn SetThreadDpiAwarenessContext(context: isize) -> isize;
    }

    #[link(name = "shcore")]
    extern "system" {
        fn GetDpiForMonitor(monitor: isize, dpi_type: i32, dpi_x: *mut u32, dpi_y: *mut u32)
            -> i32;
    }

    unsafe extern "system" fn enum_proc(
        monitor: isize,
        _hdc: isize,
        _rect: *const WinRect,
        param: isize,
    ) -> i32 {
        if param == 0 || monitor == MONITOR_DEFAULTTONULL {
            return 1;
        }
        let screens = &mut *(param as *mut Vec<ScreenInfo>);
        let mut info = MonitorInfo {
            cb_size: size_of::<MonitorInfo>() as u32,
            ..MonitorInfo::default()
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return 1;
        }
        let (mut dpi_x, mut dpi_y) = (0u32, 0u32);
        let dpi = if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) == 0
            && dpi_x > 0
        {
            dpi_x
        } else {
            96
        };
        screens.push(ScreenInfo {
            left: info.monitor.left,
            top: info.monitor.top,
            width: info.monitor.right - info.monitor.left,
            height: info.monitor.bottom - info.monitor.top,
            work_left: info.work.left,
            work_top: info.work.top,
            work_width: info.work.right - info.work.left,
            work_height: info.work.bottom - info.work.top,
            primary: (info.flags & MONITORINFOF_PRIMARY) != 0,
            dpi,
            scale_factor: f64::from(dpi) / 96.0,
        });
        1
    }

    pub fn enumerate_screens() -> Vec<ScreenInfo> {
        let mut screens: Vec<ScreenInfo> = Vec::new();
        unsafe {
            // Per-monitor-aware enumeration on THIS thread only: the
            // host process may be DPI-unaware (the relay proxy is),
            // which would virtualize rects and pin every DPI to 96 —
            // a different coordinate space than the driver reports.
            // Thread context keeps the rest of the process untouched.
            const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;
            let previous = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = EnumDisplayMonitors(
                0,
                null_mut::<WinRect>(),
                enum_proc,
                &mut screens as *mut Vec<ScreenInfo> as isize,
            );
            if previous != 0 {
                let _ = SetThreadDpiAwarenessContext(previous);
            }
        }
        screens
    }
}

/// Execute the `list_screens` synthetic. `args` is currently unused (the
/// tool takes no parameters) but the signature mirrors the other
/// dispatch arms so routing stays uniform.
pub(super) fn execute_list_screens(args: &Value) -> Value {
    let _ = args;
    #[cfg(windows)]
    {
        let screens = imp::enumerate_screens();
        if screens.is_empty() {
            return screens_error_envelope("list_screens: no monitors enumerated on this host");
        }
        screens_envelope(screens)
    }
    #[cfg(not(windows))]
    {
        screens_error_envelope("list_screens is Windows-only on this host")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_screens() -> Vec<ScreenInfo> {
        vec![
            ScreenInfo {
                left: 0,
                top: 0,
                width: 1920,
                height: 1080,
                work_left: 0,
                work_top: 0,
                work_width: 1920,
                work_height: 1040,
                primary: true,
                dpi: 96,
                scale_factor: 1.0,
            },
            ScreenInfo {
                left: -2560,
                top: 0,
                width: 2560,
                height: 1440,
                work_left: -2560,
                work_top: 0,
                work_width: 2560,
                work_height: 1400,
                primary: false,
                dpi: 144,
                scale_factor: 1.5,
            },
        ]
    }

    #[test]
    fn screens_text_and_envelope_shape() {
        let text = format_screens_text(&sample_screens());
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3, "{text}");
        assert!(
            lines[0].starts_with("screen[0] 1920x1080 @ (0,0) work=1920x1040"),
            "{text}"
        );
        assert!(lines[0].contains("primary"), "{text}");
        assert!(lines[0].contains("dpi=96"), "{text}");
        assert!(lines[0].contains("scale=1"), "{text}");
        assert!(
            lines[1].starts_with("screen[1] 2560x1440 @ (-2560,0) work=2560x1400"),
            "{text}"
        );
        assert!(lines[1].contains("dpi=144"), "{text}");
        assert!(lines[1].contains("scale=1.5"), "{text}");
        assert!(lines[2].starts_with("[coord]"), "{text}");

        let envelope = screens_envelope(sample_screens());
        assert_eq!(envelope["isError"], false);
        assert_eq!(envelope["structuredContent"]["count"], 2);
        assert_eq!(envelope["structuredContent"]["primary_index"], 0);
        let screens = envelope["structuredContent"]["screens"].as_array().unwrap();
        assert_eq!(screens.len(), 2);
        assert_eq!(screens[0]["index"], 0);
        assert_eq!(screens[0]["primary"], true);
        assert_eq!(screens[0]["dpi"], 96);
        assert_eq!(screens[0]["scale_factor"], 1.0);
        assert_eq!(screens[1]["index"], 1);
        assert_eq!(screens[1]["left"], -2560);
        assert_eq!(screens[1]["primary"], false);
        assert_eq!(screens[1]["scale_factor"], 1.5);
        assert_eq!(envelope["content"][0]["type"], "text");
    }

    #[test]
    fn screens_envelope_primary_index_follows_flag() {
        let mut screens = sample_screens();
        screens[0].primary = false;
        screens[1].primary = true;
        let envelope = screens_envelope(screens);
        assert_eq!(envelope["structuredContent"]["primary_index"], 1);
    }

    #[test]
    fn execute_list_screens_returns_honest_envelope() {
        let res = execute_list_screens(&json!({}));
        let sc = &res["structuredContent"];
        assert!(sc["screens"].is_array(), "{res}");
        assert_eq!(
            sc["count"].as_u64().unwrap_or(0) as usize,
            sc["screens"].as_array().unwrap().len(),
            "{res}"
        );
        #[cfg(windows)]
        {
            // A Windows host with a desktop session enumerates real
            // monitors; a headless one reports the honest error instead.
            if res["isError"] == false {
                assert!(sc["count"].as_u64().unwrap_or(0) >= 1, "{res}");
            } else {
                assert!(
                    res["content"][0]["text"]
                        .as_str()
                        .unwrap_or_default()
                        .contains("list_screens"),
                    "{res}"
                );
            }
        }
        #[cfg(not(windows))]
        {
            assert_eq!(res["isError"], true);
            assert!(
                res["content"][0]["text"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("list_screens is Windows-only on this host"),
                "{res}"
            );
        }
    }
}
