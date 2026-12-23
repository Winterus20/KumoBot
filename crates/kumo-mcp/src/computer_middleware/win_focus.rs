//! Win32 foreground activation, Z-order occlusion inspection, and PID window
//! lookup for `computer-` middleware. Portable no-op stubs on non-Windows.

use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForegroundOutcome {
    Foreground,
    Blocked {
        actual_fg_hwnd: Option<isize>,
        actual_fg_title: Option<String>,
    },
    Minimized,
    InvalidWindow,
    Unsupported,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WindowVisibilityInfo {
    /// `true` only when `hwnd` resolved to a real Win32 window on Windows.
    /// Fake test HWNDs and non-Windows platforms return `valid: false` so
    /// synthetic tests do not emit live Win32 warnings.
    pub valid: bool,
    pub is_visible: bool,
    pub is_foreground: bool,
    pub is_minimized: bool,
    pub is_cloaked: bool,
    pub actual_fg_hwnd: Option<isize>,
    pub actual_fg_title: Option<String>,
    pub occluded_by: Option<String>,
    pub overlap_ratio_pct: u8,
}

impl WindowVisibilityInfo {
    pub fn needs_attention(&self) -> bool {
        self.valid
            && (!self.is_foreground
                || !self.is_visible
                || self.is_minimized
                || self.is_cloaked
                || self.occluded_by.is_some())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl ScreenRect {
    pub fn width(self) -> i64 {
        (self.right - self.left).max(0) as i64
    }

    pub fn height(self) -> i64 {
        (self.bottom - self.top).max(0) as i64
    }

    pub fn area(self) -> i64 {
        self.width() * self.height()
    }
}

pub const WS_EX_TOOLWINDOW: i32 = 0x0000_0080;

pub fn should_skip_z_order_window(
    class_name: &str,
    ex_style: i32,
    visible: bool,
    minimized: bool,
    cloaked: bool,
    rect: ScreenRect,
) -> bool {
    if !visible || minimized || cloaked || rect.area() <= 0 {
        return true;
    }
    if (ex_style & WS_EX_TOOLWINDOW) != 0 {
        return true;
    }
    class_name.starts_with("KumoComputerOverlay") || matches!(class_name, "Progman" | "WorkerW")
}

/// Exact union area of axis-aligned rectangles via horizontal scanline sweep.
fn union_area(rects: &[ScreenRect]) -> i64 {
    if rects.is_empty() {
        return 0;
    }
    if rects.len() == 1 {
        return rects[0].area();
    }
    let mut by_left = rects.to_vec();
    by_left.sort_unstable_by_key(|r| r.left);

    let mut ys: Vec<i32> = Vec::with_capacity(by_left.len() * 2);
    for r in &by_left {
        ys.push(r.top);
        ys.push(r.bottom);
    }
    ys.sort_unstable();
    ys.dedup();

    let mut total: i64 = 0;
    for win in ys.windows(2) {
        let y0 = win[0];
        let y1 = win[1];
        let dy = (y1 - y0) as i64;
        if dy <= 0 {
            continue;
        }
        let mut x_covered: i64 = 0;
        let mut cur_start: Option<i32> = None;
        let mut cur_end: i32 = 0;
        for r in &by_left {
            if r.top <= y0 && r.bottom >= y1 {
                match cur_start {
                    None => {
                        cur_start = Some(r.left);
                        cur_end = r.right;
                    }
                    Some(start) => {
                        if r.left <= cur_end {
                            cur_end = cur_end.max(r.right);
                        } else {
                            x_covered += (cur_end - start) as i64;
                            cur_start = Some(r.left);
                            cur_end = r.right;
                        }
                    }
                }
            }
        }
        if let Some(start) = cur_start {
            x_covered += (cur_end - start) as i64;
        }
        total += x_covered * dy;
    }
    total
}

/// Compute whether higher-Z windows significantly occlude `target` (>= 25%
/// cumulative union coverage of target area or covering the target center).
pub fn compute_occlusion(
    target: ScreenRect,
    higher_windows: &[(String, ScreenRect)],
) -> (Option<String>, u8) {
    let target_area = target.area();
    if target_area <= 0 {
        return (None, 0);
    }
    let cx = target.left + (target.right - target.left) / 2;
    let cy = target.top + (target.bottom - target.top) / 2;

    let mut best_area: i64 = 0;
    let mut best_title: Option<String> = None;
    let mut center_cover: Option<String> = None;
    let mut clipped: Vec<ScreenRect> = Vec::new();

    for (title, r) in higher_windows {
        let ix1 = target.left.max(r.left);
        let iy1 = target.top.max(r.top);
        let ix2 = target.right.min(r.right);
        let iy2 = target.bottom.min(r.bottom);
        let clipped_rect = ScreenRect {
            left: ix1,
            top: iy1,
            right: ix2,
            bottom: iy2,
        };
        let area = clipped_rect.area();
        if area <= 0 {
            continue;
        }
        clipped.push(clipped_rect);
        let covers_center = cx >= r.left && cx < r.right && cy >= r.top && cy < r.bottom;
        if covers_center && center_cover.is_none() {
            center_cover = Some(title.clone());
        }
        if area > best_area {
            best_area = area;
            best_title = Some(title.clone());
        }
    }

    let union_pct = ((union_area(&clipped) * 100) / target_area).min(100) as u8;
    if union_pct >= 25 {
        return (best_title, union_pct);
    }
    if let Some(title) = center_cover {
        return (Some(title), union_pct);
    }
    (None, union_pct)
}

pub fn format_visibility_warning(info: &WindowVisibilityInfo) -> Option<String> {
    if !info.needs_attention() {
        return None;
    }
    let covered = info.occluded_by.as_deref().unwrap_or("none");
    let fg = info.actual_fg_title.as_deref().unwrap_or("unknown");
    Some(format!(
        "[WARNING: WINDOW NOT FOREGROUND / OCCLUDED — covered_by=\"{covered}\", foreground=\"{fg}\", minimized={}, cloaked={}, visible={}, overlap={}%; UIA tree reflects this background window, NOT what the user currently sees on screen. Call bring_to_front before foreground actions.]",
        info.is_minimized, info.is_cloaked, info.is_visible, info.overlap_ratio_pct
    ))
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::ptr::null_mut;

    use super::{
        compute_occlusion, should_skip_z_order_window, ForegroundOutcome, ScreenRect,
        WindowVisibilityInfo,
    };

    const ASFW_ANY: u32 = 0xFFFF_FFFF;
    const SW_SHOW: i32 = 5;
    const SW_RESTORE: i32 = 9;
    const GW_HWNDPREV: u32 = 3;
    const GW_OWNER: u32 = 4;
    const GWL_EXSTYLE: i32 = -20;
    const DWMWA_CLOAKED: u32 = 14;
    const MAX_Z_WALK: usize = 512;
    const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct WinRect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    impl From<WinRect> for ScreenRect {
        fn from(r: WinRect) -> Self {
            Self {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            }
        }
    }

    #[link(name = "user32")]
    extern "system" {
        fn IsWindow(hwnd: isize) -> i32;
        fn IsWindowVisible(hwnd: isize) -> i32;
        fn IsIconic(hwnd: isize) -> i32;
        fn GetForegroundWindow() -> isize;
        fn GetWindow(hwnd: isize, u_cmd: u32) -> isize;
        fn GetWindowRect(hwnd: isize, lp_rect: *mut WinRect) -> i32;
        fn GetWindowTextW(hwnd: isize, lp_string: *mut u16, n_max_count: i32) -> i32;
        fn GetClassNameW(hwnd: isize, lp_class_name: *mut u16, n_max_count: i32) -> i32;
        fn GetWindowLongW(hwnd: isize, n_index: i32) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, lpdw_process_id: *mut u32) -> u32;
        fn AllowSetForegroundWindow(dw_process_id: u32) -> i32;
        fn AttachThreadInput(id_attach: u32, id_attach_to: u32, f_attach: i32) -> i32;
        fn BringWindowToTop(hwnd: isize) -> i32;
        fn ShowWindow(hwnd: isize, n_cmd_show: i32) -> i32;
        fn SetForegroundWindow(hwnd: isize) -> i32;
        fn SwitchToThisWindow(hwnd: isize, f_alt_tab: i32);
        fn SetThreadDpiAwarenessContext(context: isize) -> isize;
        fn EnumWindows(
            lp_enum_func: unsafe extern "system" fn(isize, isize) -> i32,
            l_param: isize,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThreadId() -> u32;
    }

    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmGetWindowAttribute(
            hwnd: isize,
            dw_attribute: u32,
            pv_attribute: *mut c_void,
            cb_attribute: u32,
        ) -> i32;
    }

    struct ThreadInputGuard {
        cur_tid: u32,
        attached: [Option<u32>; 2],
    }

    impl ThreadInputGuard {
        unsafe fn attach(cur_tid: u32, fg_tid: u32, target_tid: u32) -> Self {
            let mut guard = Self {
                cur_tid,
                attached: [None, None],
            };
            if fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, 1) != 0 {
                guard.attached[0] = Some(fg_tid);
            }
            if target_tid != 0
                && target_tid != cur_tid
                && target_tid != fg_tid
                && AttachThreadInput(cur_tid, target_tid, 1) != 0
            {
                guard.attached[1] = Some(target_tid);
            }
            guard
        }
    }

    impl Drop for ThreadInputGuard {
        fn drop(&mut self) {
            for tid in self.attached.into_iter().flatten() {
                unsafe {
                    let _ = AttachThreadInput(self.cur_tid, tid, 0);
                }
            }
        }
    }

    struct ThreadDpiAwarenessGuard {
        previous: isize,
    }

    impl ThreadDpiAwarenessGuard {
        fn enter_per_monitor_v2() -> Self {
            let previous =
                unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
            Self { previous }
        }
    }

    impl Drop for ThreadDpiAwarenessGuard {
        fn drop(&mut self) {
            if self.previous != 0 {
                unsafe {
                    let _ = SetThreadDpiAwarenessContext(self.previous);
                }
            }
        }
    }

    fn window_text(hwnd: isize) -> Option<String> {
        if hwnd == 0 {
            return None;
        }
        let mut buf = [0u16; 256];
        let len = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if len <= 0 {
            return None;
        }
        let s = String::from_utf16_lossy(&buf[..len as usize])
            .trim()
            .to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }

    fn window_class(hwnd: isize) -> String {
        if hwnd == 0 {
            return String::new();
        }
        let mut buf = [0u16; 128];
        let len = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if len <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..len as usize])
    }

    fn is_window_cloaked(hwnd: isize) -> bool {
        let mut cloaked: u32 = 0;
        let hr = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                (&mut cloaked as *mut u32).cast::<c_void>(),
                std::mem::size_of::<u32>() as u32,
            )
        };
        hr == 0 && cloaked != 0
    }

    fn window_rect(hwnd: isize) -> Option<ScreenRect> {
        let mut rect = WinRect::default();
        if unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
            return None;
        }
        Some(rect.into())
    }

    pub fn allow_set_foreground_any() {
        unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
        }
    }

    pub fn try_activate_step(hwnd: isize) -> Option<ForegroundOutcome> {
        if hwnd == 0 || unsafe { IsWindow(hwnd) } == 0 {
            return Some(ForegroundOutcome::InvalidWindow);
        }
        unsafe {
            if IsIconic(hwnd) != 0 {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            if GetForegroundWindow() == hwnd {
                return Some(ForegroundOutcome::Foreground);
            }
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let cur_tid = GetCurrentThreadId();
            let fg = GetForegroundWindow();
            let fg_tid = if fg != 0 {
                GetWindowThreadProcessId(fg, null_mut())
            } else {
                0
            };
            let target_tid = GetWindowThreadProcessId(hwnd, null_mut());
            {
                let _guard = ThreadInputGuard::attach(cur_tid, fg_tid, target_tid);
                let _ = BringWindowToTop(hwnd);
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetForegroundWindow(hwnd);
            }
            if GetForegroundWindow() == hwnd {
                return Some(ForegroundOutcome::Foreground);
            }
            SwitchToThisWindow(hwnd, 1);
            if GetForegroundWindow() == hwnd {
                return Some(ForegroundOutcome::Foreground);
            }
        }
        None
    }

    pub fn verify_foreground_now(hwnd: isize) -> ForegroundOutcome {
        if hwnd == 0 || unsafe { IsWindow(hwnd) } == 0 {
            return ForegroundOutcome::InvalidWindow;
        }
        let fg = unsafe { GetForegroundWindow() };
        if fg == hwnd {
            return ForegroundOutcome::Foreground;
        }
        if unsafe { IsIconic(hwnd) } != 0 {
            return ForegroundOutcome::Minimized;
        }
        let actual_fg_hwnd = (fg != 0).then_some(fg);
        let actual_fg_title = actual_fg_hwnd.and_then(|h| {
            window_text(h).or_else(|| Some(window_class(h)).filter(|s| !s.is_empty()))
        });
        ForegroundOutcome::Blocked {
            actual_fg_hwnd,
            actual_fg_title,
        }
    }

    pub fn inspect_window_visibility(hwnd: isize) -> WindowVisibilityInfo {
        if hwnd == 0 || unsafe { IsWindow(hwnd) } == 0 {
            return WindowVisibilityInfo::default();
        }
        let is_visible = unsafe { IsWindowVisible(hwnd) } != 0;
        let is_minimized = unsafe { IsIconic(hwnd) } != 0;
        let is_cloaked = is_window_cloaked(hwnd);
        let fg = unsafe { GetForegroundWindow() };
        let is_foreground = fg == hwnd;
        let actual_fg_hwnd = (fg != 0).then_some(fg);
        let actual_fg_title = actual_fg_hwnd.and_then(|h| {
            window_text(h).or_else(|| Some(window_class(h)).filter(|s| !s.is_empty()))
        });

        let mut occluded_by = None;
        let mut overlap_ratio_pct = 0;

        if is_visible && !is_minimized && !is_cloaked {
            // Match `screens.rs`: resolve window rects in physical
            // per-monitor-DPI-aware pixels on this thread only.
            let _dpi_guard = ThreadDpiAwarenessGuard::enter_per_monitor_v2();
            if let Some(target_rect) = window_rect(hwnd) {
                let mut higher = Vec::new();
                let mut cur = unsafe { GetWindow(hwnd, GW_HWNDPREV) };
                for _ in 0..MAX_Z_WALK {
                    if cur == 0 {
                        break;
                    }
                    let class_name = window_class(cur);
                    let ex_style = unsafe { GetWindowLongW(cur, GWL_EXSTYLE) };
                    let visible = unsafe { IsWindowVisible(cur) } != 0;
                    let minimized = unsafe { IsIconic(cur) } != 0;
                    let cloaked = is_window_cloaked(cur);
                    let rect = window_rect(cur).unwrap_or(ScreenRect {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    });
                    if !should_skip_z_order_window(
                        &class_name,
                        ex_style,
                        visible,
                        minimized,
                        cloaked,
                        rect,
                    ) {
                        let label = window_text(cur).unwrap_or_else(|| {
                            if class_name.is_empty() {
                                "<untitled>".to_string()
                            } else {
                                class_name
                            }
                        });
                        higher.push((label, rect));
                    }
                    cur = unsafe { GetWindow(cur, GW_HWNDPREV) };
                }
                let (occ, pct) = compute_occlusion(target_rect, &higher);
                occluded_by = occ;
                overlap_ratio_pct = pct;
            }
        }

        WindowVisibilityInfo {
            valid: true,
            is_visible,
            is_foreground,
            is_minimized,
            is_cloaked,
            actual_fg_hwnd,
            actual_fg_title,
            occluded_by,
            overlap_ratio_pct,
        }
    }

    struct EnumPidState {
        target_pid: u32,
        best: Option<(isize, i64)>,
    }

    unsafe extern "system" fn enum_pid_proc(hwnd: isize, l_param: isize) -> i32 {
        let state = &mut *(l_param as *mut EnumPidState);
        let mut win_pid: u32 = 0;
        let _ = GetWindowThreadProcessId(hwnd, &mut win_pid);
        if win_pid != state.target_pid {
            return 1;
        }
        if IsWindowVisible(hwnd) == 0 || is_window_cloaked(hwnd) {
            return 1;
        }
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
        if (ex_style & super::WS_EX_TOOLWINDOW) != 0 {
            return 1;
        }
        if GetWindow(hwnd, GW_OWNER) != 0 {
            return 1;
        }
        let Some(rect) = window_rect(hwnd) else {
            return 1;
        };
        let area = rect.area();
        if area <= 0 {
            return 1;
        }
        let class_name = window_class(hwnd);
        if class_name.starts_with("KumoComputerOverlay") {
            return 1;
        }
        let title_bonus: i64 = if window_text(hwnd).is_some() {
            10_000_000
        } else {
            0
        };
        let score = area.saturating_add(title_bonus);
        if state.best.is_none_or(|(_, best_score)| score > best_score) {
            state.best = Some((hwnd, score));
        }
        1
    }

    pub fn find_visible_window_for_pid(pid: u32) -> Option<isize> {
        if pid == 0 {
            return None;
        }
        let mut state = EnumPidState {
            target_pid: pid,
            best: None,
        };
        unsafe {
            let _ = EnumWindows(enum_pid_proc, (&mut state as *mut EnumPidState) as isize);
        }
        state.best.map(|(hwnd, _)| hwnd)
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{ForegroundOutcome, WindowVisibilityInfo};

    pub fn allow_set_foreground_any() {}

    pub fn try_activate_step(_hwnd: isize) -> Option<ForegroundOutcome> {
        Some(ForegroundOutcome::Unsupported)
    }

    pub fn verify_foreground_now(_hwnd: isize) -> ForegroundOutcome {
        ForegroundOutcome::Unsupported
    }

    pub fn inspect_window_visibility(_hwnd: isize) -> WindowVisibilityInfo {
        WindowVisibilityInfo::default()
    }

    pub fn find_visible_window_for_pid(_pid: u32) -> Option<isize> {
        None
    }
}

pub use imp::{allow_set_foreground_any, find_visible_window_for_pid, inspect_window_visibility};

/// Attempt to bring `hwnd` to the Windows foreground and verify via
/// `GetForegroundWindow()`. Retries settle checks up to 3 × 50 ms.
pub async fn force_window_foreground(hwnd: isize) -> ForegroundOutcome {
    if let Some(outcome) = imp::try_activate_step(hwnd) {
        return outcome;
    }
    for _ in 0..3 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        let check = imp::verify_foreground_now(hwnd);
        if matches!(
            check,
            ForegroundOutcome::Foreground
                | ForegroundOutcome::InvalidWindow
                | ForegroundOutcome::Unsupported
        ) {
            return check;
        }
    }
    if let Some(outcome) = imp::try_activate_step(hwnd) {
        return outcome;
    }
    imp::verify_foreground_now(hwnd)
}
