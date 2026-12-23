//! Input lock: while the bot holds computer control, low-level
//! mouse/keyboard hooks (`WH_MOUSE_LL` / `WH_KEYBOARD_LL` on
//! Windows) swallow the user's *hardware* input everywhere except
//! on the overlay's own buttons, so the bot's injected `SendInput`
//! events are the only ones reaching the desktop.
//!
//! The decision itself is pure ([`lock_allows_mouse`] /
//! [`lock_allows_key`]): an event passes iff it is injected
//! (OS-set `LLMHF_INJECTED` / `LLKHF_INJECTED` flag — that is the
//! agent's own `SendInput`, which must stay outside the lock), or
//! it is a mouse *move* (`WM_MOUSEMOVE`). Movement stays open by
//! user decision ("hareket açık, tıklama kısıtlı"): swallowing
//! moves made the user's pointer feel frozen system-wide (worst
//! while the overlay windows were invisible), and a bare move
//! cannot click, type, hand control back, or otherwise act — only
//! the user watching the desktop needs the cursor to track. All
//! other hardware mouse events (clicks, wheel) pass only over the
//! Devral pill, the × button, or an approval-card button while the
//! card is visible (expanded by [`LOCK_SLOP_PX`]) so the user can
//! still take over, stop the session, or answer a pending
//! approval. The narration bubble is deliberately never in the
//! pass-list: it is a readout, not a control. Every other hardware
//! keyboard event is swallowed; the secure attention sequence
//! (Ctrl+Alt+Del / SAS) is handled by the OS on the secure desktop
//! and cannot be intercepted by these hooks either way.
//!
//! The Windows hook callbacks are deliberately allocation-free and
//! lock-free: they read only the [`AtomicI32`] allow-rectangles
//! and flags in [`STATE`] and compare. When the process dies the
//! OS removes the hooks with it (fail-open by construction); the
//! explicit unhook calls on every exit path are belt-and-braces.
//! Hooks do not run on the UAC secure desktop, so during a secure
//! prompt the desktop is unlocked again — accepted, and noted
//! here rather than worked around.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

use super::MonitorRect;

/// Pointer slop (px) around the pill/×/approval-button rectangles:
/// 0 px so clicks in transparent rounded-corner halos never pass the
/// hook and leak into underlying desktop windows.
pub const LOCK_SLOP_PX: i32 = 0;
/// `LLMHF_INJECTED`: the mouse event was synthesized (SendInput).
pub const LLMHF_INJECTED: u32 = 0x0000_0001;
/// `LLKHF_INJECTED`: the keyboard event was synthesized.
pub const LLKHF_INJECTED: u32 = 0x0000_0010;
/// `WM_APP + 0x11`: posted to the pill window when hardware `Esc`
/// requests an emergency takeover while the input lock is active.
#[allow(dead_code)] // consumed by the Win32 window procedure
pub const WM_APP_EMERGENCY_TAKEOVER: u32 = 0x8000 + 0x11;

const VK_SHIFT: u32 = 0x10;
const VK_CONTROL: u32 = 0x11;
const VK_MENU: u32 = 0x12;
const VK_ESCAPE: u32 = 0x1B;
const VK_LWIN: u32 = 0x5B;
const VK_RWIN: u32 = 0x5C;
const VK_LSHIFT: u32 = 0xA0;
const VK_RSHIFT: u32 = 0xA1;
const VK_LCONTROL: u32 = 0xA2;
const VK_RCONTROL: u32 = 0xA3;
const VK_LMENU: u32 = 0xA4;
const VK_RMENU: u32 = 0xA5;

/// Whether a mouse event may pass the input lock. Injected events
/// always pass, and so do mouse *moves* (`is_move`, i.e.
/// `WM_MOUSEMOVE`): movement stays open while clicks stay
/// restricted — a move alone cannot act on the desktop, and
/// swallowing moves froze the user's pointer system-wide. Every
/// other hardware event (clicks, and the wheel: `WM_MOUSEWHEEL`
/// is *not* a move, so the hook passes `is_move = false` for it)
/// passes only inside the pill, ×, or approval-card button
/// rectangles (plus [`LOCK_SLOP_PX`]); a hidden button is `None`
/// and never passes (rect edges are exclusive, like `RECT`). The
/// approval rects are `Some` exactly while the approval card is
/// visible, so its buttons stay clickable under the lock and dead
/// the moment the card hides.
pub fn lock_allows_mouse(
    injected: bool,
    is_move: bool,
    point: (i32, i32),
    pill: Option<MonitorRect>,
    close: Option<MonitorRect>,
    approval_allow: Option<MonitorRect>,
    approval_deny: Option<MonitorRect>,
) -> bool {
    if injected || is_move {
        return true;
    }
    pill.is_some_and(|rect| point_in_rect_with_slop(point, rect, LOCK_SLOP_PX))
        || close.is_some_and(|rect| point_in_rect_with_slop(point, rect, LOCK_SLOP_PX))
        || approval_allow.is_some_and(|rect| point_in_rect_with_slop(point, rect, LOCK_SLOP_PX))
        || approval_deny.is_some_and(|rect| point_in_rect_with_slop(point, rect, LOCK_SLOP_PX))
}

/// Whether a keyboard event may pass the input lock: only
/// injected (synthesized) events do for general keys.
#[allow(dead_code)] // unit-test regression helper
pub fn lock_allows_key(injected: bool) -> bool {
    injected
}

/// Outcome of inspecting one low-level keyboard event while locked.
#[allow(dead_code)] // called from the Windows LL hook and unit tests
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyLockAction {
    /// Forward to `CallNextHookEx`.
    Pass,
    /// Swallow (`return 1` from `WH_KEYBOARD_LL`).
    Swallow,
    /// Swallow and trigger emergency `Esc` takeover on the pill window.
    EmergencyTakeover,
}

/// Whether `vk_code` is a Shift / Ctrl / Alt / Win modifier key.
#[allow(dead_code)] // called from classify_key_event
pub fn is_modifier_vk(vk_code: u32) -> bool {
    matches!(
        vk_code,
        VK_SHIFT
            | VK_CONTROL
            | VK_MENU
            | VK_LWIN
            | VK_RWIN
            | VK_LSHIFT
            | VK_RSHIFT
            | VK_LCONTROL
            | VK_RCONTROL
            | VK_LMENU
            | VK_RMENU
    )
}

/// Classify a low-level keyboard event under the active lock:
/// - Injected events (`SendInput`) always pass.
/// - Hardware modifier key-ups (`WM_KEYUP` / `WM_SYSKEYUP`) always
///   pass so modifiers held before lock activation cannot get stuck
///   down and corrupt the agent's `SendInput` calls.
/// - Hardware `Esc` key-down triggers emergency takeover (while
///   swallowing the key itself so the underlying app never sees it).
/// - Every other hardware key event is swallowed.
#[allow(dead_code)] // called from the Windows LL hook and unit tests
pub fn classify_key_event(
    injected: bool,
    vk_code: u32,
    is_key_up: bool,
    is_key_down: bool,
) -> KeyLockAction {
    if injected {
        return KeyLockAction::Pass;
    }
    if is_key_up && is_modifier_vk(vk_code) {
        return KeyLockAction::Pass;
    }
    if is_key_down && vk_code == VK_ESCAPE {
        return KeyLockAction::EmergencyTakeover;
    }
    KeyLockAction::Swallow
}

fn point_in_rect_with_slop(point: (i32, i32), rect: MonitorRect, slop: i32) -> bool {
    point.0 >= rect.left - slop
        && point.0 < rect.right + slop
        && point.1 >= rect.top - slop
        && point.1 < rect.bottom + slop
}

/// Lock state shared with the hook callbacks. Pure lock-free atomics
/// with a versioned seqlock (`seq`) so the hook callbacks read
/// consistent allow-rectangles in <1 µs without any mutex.
#[derive(Debug)]
struct LockState {
    active: AtomicBool,
    seq: AtomicU64,
    pill_present: AtomicBool,
    close_present: AtomicBool,
    approval_allow_present: AtomicBool,
    approval_deny_present: AtomicBool,
    pill_left: AtomicI32,
    pill_top: AtomicI32,
    pill_right: AtomicI32,
    pill_bottom: AtomicI32,
    close_left: AtomicI32,
    close_top: AtomicI32,
    close_right: AtomicI32,
    close_bottom: AtomicI32,
    approval_allow_left: AtomicI32,
    approval_allow_top: AtomicI32,
    approval_allow_right: AtomicI32,
    approval_allow_bottom: AtomicI32,
    approval_deny_left: AtomicI32,
    approval_deny_top: AtomicI32,
    approval_deny_right: AtomicI32,
    approval_deny_bottom: AtomicI32,
}

impl LockState {
    const fn new() -> Self {
        Self {
            active: AtomicBool::new(false),
            seq: AtomicU64::new(0),
            pill_present: AtomicBool::new(false),
            close_present: AtomicBool::new(false),
            approval_allow_present: AtomicBool::new(false),
            approval_deny_present: AtomicBool::new(false),
            pill_left: AtomicI32::new(0),
            pill_top: AtomicI32::new(0),
            pill_right: AtomicI32::new(0),
            pill_bottom: AtomicI32::new(0),
            close_left: AtomicI32::new(0),
            close_top: AtomicI32::new(0),
            close_right: AtomicI32::new(0),
            close_bottom: AtomicI32::new(0),
            approval_allow_left: AtomicI32::new(0),
            approval_allow_top: AtomicI32::new(0),
            approval_allow_right: AtomicI32::new(0),
            approval_allow_bottom: AtomicI32::new(0),
            approval_deny_left: AtomicI32::new(0),
            approval_deny_top: AtomicI32::new(0),
            approval_deny_right: AtomicI32::new(0),
            approval_deny_bottom: AtomicI32::new(0),
        }
    }

    fn set_one(
        present: &AtomicBool,
        left: &AtomicI32,
        top: &AtomicI32,
        right: &AtomicI32,
        bottom: &AtomicI32,
        rect: Option<MonitorRect>,
    ) {
        present.store(rect.is_some(), Ordering::Relaxed);
        if let Some(rect) = rect {
            left.store(rect.left, Ordering::Relaxed);
            top.store(rect.top, Ordering::Relaxed);
            right.store(rect.right, Ordering::Relaxed);
            bottom.store(rect.bottom, Ordering::Relaxed);
        }
    }

    fn read_one(
        present: &AtomicBool,
        left: &AtomicI32,
        top: &AtomicI32,
        right: &AtomicI32,
        bottom: &AtomicI32,
        ordering: Ordering,
    ) -> Option<MonitorRect> {
        present.load(ordering).then(|| MonitorRect {
            left: left.load(ordering),
            top: top.load(ordering),
            right: right.load(ordering),
            bottom: bottom.load(ordering),
        })
    }

    fn set_rects(
        &self,
        pill: Option<MonitorRect>,
        close: Option<MonitorRect>,
        approval_allow: Option<MonitorRect>,
        approval_deny: Option<MonitorRect>,
    ) {
        // Single-writer seqlock: odd version while updating, even when published.
        self.seq.fetch_add(1, Ordering::AcqRel);
        Self::set_one(
            &self.pill_present,
            &self.pill_left,
            &self.pill_top,
            &self.pill_right,
            &self.pill_bottom,
            pill,
        );
        Self::set_one(
            &self.close_present,
            &self.close_left,
            &self.close_top,
            &self.close_right,
            &self.close_bottom,
            close,
        );
        Self::set_one(
            &self.approval_allow_present,
            &self.approval_allow_left,
            &self.approval_allow_top,
            &self.approval_allow_right,
            &self.approval_allow_bottom,
            approval_allow,
        );
        Self::set_one(
            &self.approval_deny_present,
            &self.approval_deny_left,
            &self.approval_deny_top,
            &self.approval_deny_right,
            &self.approval_deny_bottom,
            approval_deny,
        );
        self.seq.fetch_add(1, Ordering::Release);
    }

    #[allow(dead_code)] // read inside the Windows LL mouse hook
    fn rects(
        &self,
    ) -> (
        Option<MonitorRect>,
        Option<MonitorRect>,
        Option<MonitorRect>,
        Option<MonitorRect>,
    ) {
        for _ in 0..16 {
            let s1 = self.seq.load(Ordering::Acquire);
            if s1 & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }
            let out = (
                Self::read_one(
                    &self.pill_present,
                    &self.pill_left,
                    &self.pill_top,
                    &self.pill_right,
                    &self.pill_bottom,
                    Ordering::Relaxed,
                ),
                Self::read_one(
                    &self.close_present,
                    &self.close_left,
                    &self.close_top,
                    &self.close_right,
                    &self.close_bottom,
                    Ordering::Relaxed,
                ),
                Self::read_one(
                    &self.approval_allow_present,
                    &self.approval_allow_left,
                    &self.approval_allow_top,
                    &self.approval_allow_right,
                    &self.approval_allow_bottom,
                    Ordering::Relaxed,
                ),
                Self::read_one(
                    &self.approval_deny_present,
                    &self.approval_deny_left,
                    &self.approval_deny_top,
                    &self.approval_deny_right,
                    &self.approval_deny_bottom,
                    Ordering::Relaxed,
                ),
            );
            std::sync::atomic::fence(Ordering::Acquire);
            if self.seq.load(Ordering::Relaxed) == s1 {
                return out;
            }
        }
        // Bounded fallback: never spin indefinitely inside a LL hook.
        (
            Self::read_one(
                &self.pill_present,
                &self.pill_left,
                &self.pill_top,
                &self.pill_right,
                &self.pill_bottom,
                Ordering::SeqCst,
            ),
            Self::read_one(
                &self.close_present,
                &self.close_left,
                &self.close_top,
                &self.close_right,
                &self.close_bottom,
                Ordering::SeqCst,
            ),
            Self::read_one(
                &self.approval_allow_present,
                &self.approval_allow_left,
                &self.approval_allow_top,
                &self.approval_allow_right,
                &self.approval_allow_bottom,
                Ordering::SeqCst,
            ),
            Self::read_one(
                &self.approval_deny_present,
                &self.approval_deny_left,
                &self.approval_deny_top,
                &self.approval_deny_right,
                &self.approval_deny_bottom,
                Ordering::SeqCst,
            ),
        )
    }
}

static STATE: LockState = LockState::new();
/// Whether the overlay currently wants the input lock active.
static WANT_ACTIVE: AtomicBool = AtomicBool::new(false);
/// Monotonic ms of the last failed `SetWindowsHookExW` attempt (0 = none),
/// allowing periodic retries with backoff rather than permanent lockout.
static LAST_INSTALL_FAIL_MS: AtomicU64 = AtomicU64::new(0);
/// Monotonic ms of the last install command posted to the hook thread.
static LAST_INSTALL_POST_MS: AtomicU64 = AtomicU64::new(0);
/// UIPI warning emitted once per lock episode if foreground is elevated.
static UIPI_WARNED: AtomicBool = AtomicBool::new(false);
/// Last foreground PID checked by `check_uipi_once` so steady-state polls
/// do not reopen the same non-elevated process every second.
static LAST_CHECKED_FG_PID: AtomicU32 = AtomicU32::new(0);
/// Pill window handle for `WM_APP_EMERGENCY_TAKEOVER` on hardware `Esc`.
#[allow(dead_code)] // read inside the Windows LL keyboard hook
static PILL_HWND: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

static MONOTONIC_EPOCH: OnceLock<Instant> = OnceLock::new();

fn monotonic_ms() -> u64 {
    let epoch = MONOTONIC_EPOCH.get_or_init(Instant::now);
    epoch.elapsed().as_millis().min(u64::MAX as u128) as u64
}

const INSTALL_RETRY_BACKOFF_MS: u64 = 2000;
const INSTALL_POST_DEBOUNCE_MS: u64 = 250;

/// Register the pill `HWND` so hardware `Esc` in `WH_KEYBOARD_LL` can
/// post [`WM_APP_EMERGENCY_TAKEOVER`] directly without locking.
#[allow(dead_code)] // called from the Win32 layer on Windows
pub fn set_pill_hwnd(hwnd: usize) {
    PILL_HWND.store(hwnd, Ordering::SeqCst);
}

/// Immediately disarm the lock in atomics (<1 µs) and signal the hook
/// thread to unhook, e.g. right when a takeover `POST` succeeds.
#[allow(dead_code)] // called from the Win32/HTTP layer on Windows
pub fn disarm_now() {
    uninstall();
}

/// Reconcile the lock with the current holder/visibility: install
/// the hooks on the dedicated hook thread when wanted, remove them
/// otherwise. Idempotent; retries failed installs with backoff.
pub fn sync(
    want_active: bool,
    pill: Option<MonitorRect>,
    close: Option<MonitorRect>,
    approval_allow: Option<MonitorRect>,
    approval_deny: Option<MonitorRect>,
) {
    STATE.set_rects(pill, close, approval_allow, approval_deny);
    if !want_active {
        uninstall();
        return;
    }
    WANT_ACTIVE.store(true, Ordering::SeqCst);
    #[cfg(windows)]
    imp::check_uipi_once();
    if STATE.active.load(Ordering::SeqCst) && is_installed() {
        return;
    }
    if is_installed() {
        STATE.active.store(true, Ordering::SeqCst);
        return;
    }
    let now = monotonic_ms();
    let last_fail = LAST_INSTALL_FAIL_MS.load(Ordering::SeqCst);
    if last_fail != 0 && now.saturating_sub(last_fail) < INSTALL_RETRY_BACKOFF_MS {
        return;
    }
    let last_post = LAST_INSTALL_POST_MS.load(Ordering::SeqCst);
    if last_post != 0 && now.saturating_sub(last_post) < INSTALL_POST_DEBOUNCE_MS {
        return;
    }
    LAST_INSTALL_POST_MS.store(now, Ordering::SeqCst);
    request_install();
}

/// Immediately disarm the lock and signal the hook thread to unhook.
/// Idempotent and safe on every exit path.
pub fn uninstall() {
    STATE.active.store(false, Ordering::SeqCst);
    WANT_ACTIVE.store(false, Ordering::SeqCst);
    LAST_INSTALL_FAIL_MS.store(0, Ordering::SeqCst);
    LAST_INSTALL_POST_MS.store(0, Ordering::SeqCst);
    UIPI_WARNED.store(false, Ordering::SeqCst);
    LAST_CHECKED_FG_PID.store(0, Ordering::Relaxed);
    #[cfg(windows)]
    imp::request_uninstall();
}

#[cfg(windows)]
fn request_install() {
    imp::request_install();
}

#[cfg(not(windows))]
fn request_install() {}

#[cfg(windows)]
fn is_installed() -> bool {
    imp::is_installed()
}

#[cfg(not(windows))]
fn is_installed() -> bool {
    false
}

// ---------------------------------------------------------------------
// Win32 low-level hooks (Windows only). The callbacks run on the
// UI thread that installed them, whenever its message loop pumps;
// they must stay trivial: the OS gives low-level hooks a bounded
// callback budget (LowLevelHooksTimeout), and a slow callback
// makes Windows silently bypass/remove the hook — another reason
// the hot path is atomics + comparisons only, never a message post
// or a lock.

#[cfg(windows)]
mod imp {
    // Win32 handle/flag names mirror the SDK (HHOOK, ...).
    #![allow(clippy::upper_case_acronyms)]

    use std::ffi::c_void;
    use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
    use std::sync::Mutex;

    use super::{
        classify_key_event, lock_allows_mouse, monotonic_ms, KeyLockAction, LAST_CHECKED_FG_PID,
        LAST_INSTALL_FAIL_MS, LLKHF_INJECTED, LLMHF_INJECTED, PILL_HWND, STATE, UIPI_WARNED,
        WANT_ACTIVE, WM_APP_EMERGENCY_TAKEOVER,
    };

    type Hhook = *mut c_void;
    type Hwnd = *mut c_void;
    type Handle = *mut c_void;

    /// `WH_KEYBOARD_LL` / `WH_MOUSE_LL` (winuser.h).
    const WH_KEYBOARD_LL: i32 = 13;
    const WH_MOUSE_LL: i32 = 14;
    /// `HC_ACTION`: the only code for which `lParam` carries a
    /// valid hook struct; negative codes must be passed on.
    const HC_ACTION: i32 = 0;
    /// `WM_MOUSEMOVE` (winuser.h): the only mouse message the lock
    /// lets through everywhere ("hareket açık, tıklama kısıtlı").
    /// `WM_MOUSEWHEEL` (0x020A) deliberately does not match here.
    const WM_MOUSEMOVE: usize = 0x0200;
    const WM_KEYDOWN: usize = 0x0100;
    const WM_KEYUP: usize = 0x0101;
    const WM_SYSKEYDOWN: usize = 0x0104;
    const WM_SYSKEYUP: usize = 0x0105;

    const WM_APP_HOOK_INSTALL: u32 = 0x8000 + 1;
    const WM_APP_HOOK_UNINSTALL: u32 = 0x8000 + 2;
    const PM_NOREMOVE: u32 = 0x0000;

    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const TOKEN_QUERY: u32 = 0x0008;
    const TOKEN_INTEGRITY_LEVEL: u32 = 25;

    static MOUSE_HOOK: AtomicUsize = AtomicUsize::new(0);
    static KEY_HOOK: AtomicUsize = AtomicUsize::new(0);
    static HOOK_THREAD_ID: AtomicU32 = AtomicU32::new(0);
    static THREAD_INIT: Mutex<()> = Mutex::new(());

    /// `POINT` (winuser.h): two `LONG`s.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct PointLl {
        x: i32,
        y: i32,
    }

    #[allow(dead_code)] // filled by GetMessageW / PeekMessageW
    #[repr(C)]
    struct Msg {
        hwnd: Hwnd,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        pt: PointLl,
        l_private: u32,
    }

    /// `MSLLHOOKSTRUCT` (winuser.h). `repr(C)` places the padding
    /// between `time` and the pointer-sized `dwExtraInfo` exactly
    /// as the SDK layout does on both bitnesses.
    #[allow(dead_code)] // fields are read by us across the FFI boundary
    #[repr(C)]
    struct MsllHookStruct {
        pt: PointLl,
        mouse_data: u32,
        flags: u32,
        time: u32,
        extra_info: usize,
    }

    /// `KBDLLHOOKSTRUCT` (winuser.h): four `DWORD`s then the
    /// pointer-sized `dwExtraInfo`.
    #[allow(dead_code)] // fields are read by us across the FFI boundary
    #[repr(C)]
    struct KbdLlHookStruct {
        vk_code: u32,
        scan_code: u32,
        flags: u32,
        time: u32,
        extra_info: usize,
    }

    #[allow(dead_code)] // attributes field is part of Win32 SID_AND_ATTRIBUTES ABI
    #[repr(C)]
    struct SidAndAttributes {
        sid: *mut c_void,
        attributes: u32,
    }

    type HookProc = unsafe extern "system" fn(i32, usize, isize) -> isize;

    #[link(name = "user32")]
    extern "system" {
        fn SetWindowsHookExW(
            id_hook: i32,
            hook_proc: Option<HookProc>,
            module: *mut c_void,
            thread_id: u32,
        ) -> Hhook;
        fn UnhookWindowsHookEx(hook: Hhook) -> i32;
        fn CallNextHookEx(hook: Hhook, code: i32, w_param: usize, l_param: isize) -> isize;
        fn GetMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
        fn PeekMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32, remove: u32) -> i32;
        fn TranslateMessage(msg: *const Msg) -> i32;
        fn DispatchMessageW(msg: *const Msg) -> isize;
        fn PostThreadMessageW(thread_id: u32, msg: u32, w_param: usize, l_param: isize) -> i32;
        fn PostMessageW(hwnd: Hwnd, msg: u32, w_param: usize, l_param: isize) -> i32;
        fn GetForegroundWindow() -> Hwnd;
        fn GetWindowThreadProcessId(hwnd: Hwnd, process_id: *mut u32) -> u32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
        fn GetLastError() -> u32;
        fn GetCurrentThreadId() -> u32;
        fn GetCurrentProcess() -> Handle;
        fn OpenProcess(access: u32, inherit: i32, process_id: u32) -> Handle;
        fn CloseHandle(object: Handle) -> i32;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn OpenProcessToken(process: Handle, access: u32, token: *mut Handle) -> i32;
        fn GetTokenInformation(
            token: Handle,
            info_class: u32,
            info: *mut c_void,
            info_len: u32,
            return_len: *mut u32,
        ) -> i32;
        fn GetSidSubAuthorityCount(sid: *mut c_void) -> *mut u8;
        fn GetSidSubAuthority(sid: *mut c_void, sub_authority: u32) -> *mut u32;
    }

    pub fn is_installed() -> bool {
        MOUSE_HOOK.load(Ordering::SeqCst) != 0 && KEY_HOOK.load(Ordering::SeqCst) != 0
    }

    fn ensure_hook_thread() -> u32 {
        let existing = HOOK_THREAD_ID.load(Ordering::SeqCst);
        if existing != 0 {
            return existing;
        }
        let _guard = THREAD_INIT.lock().unwrap_or_else(|p| p.into_inner());
        let existing = HOOK_THREAD_ID.load(Ordering::SeqCst);
        if existing != 0 {
            return existing;
        }
        let (tx, rx) = std::sync::mpsc::sync_channel::<u32>(1);
        let spawned = std::thread::Builder::new()
            .name("kumo-input-lock-hook".to_string())
            .spawn(move || {
                // SAFETY: force message-queue creation on this dedicated
                // hook-only thread before publishing its thread id.
                unsafe {
                    let mut msg: Msg = std::mem::zeroed();
                    PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
                    let tid = GetCurrentThreadId();
                    let _ = tx.send(tid);
                    loop {
                        let ret = GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
                        if ret <= 0 {
                            break;
                        }
                        match msg.message {
                            WM_APP_HOOK_INSTALL => {
                                if WANT_ACTIVE.load(Ordering::SeqCst) {
                                    if install_on_hook_thread() {
                                        if WANT_ACTIVE.load(Ordering::SeqCst) {
                                            STATE.active.store(true, Ordering::SeqCst);
                                            LAST_INSTALL_FAIL_MS.store(0, Ordering::SeqCst);
                                        } else {
                                            uninstall_on_hook_thread();
                                        }
                                    } else {
                                        LAST_INSTALL_FAIL_MS
                                            .store(monotonic_ms().max(1), Ordering::SeqCst);
                                    }
                                }
                            }
                            WM_APP_HOOK_UNINSTALL => {
                                uninstall_on_hook_thread();
                            }
                            _ => {
                                TranslateMessage(&msg);
                                DispatchMessageW(&msg);
                            }
                        }
                    }
                    uninstall_on_hook_thread();
                }
            });
        match spawned {
            Ok(_) => {
                if let Ok(tid) = rx.recv() {
                    HOOK_THREAD_ID.store(tid, Ordering::SeqCst);
                    return tid;
                }
            }
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "computer overlay input lock: failed to spawn hook thread"
                );
            }
        }
        0
    }

    pub fn request_install() {
        let tid = ensure_hook_thread();
        if tid != 0 {
            // SAFETY: `tid` belongs to our dedicated hook thread with an
            // active message queue.
            unsafe {
                PostThreadMessageW(tid, WM_APP_HOOK_INSTALL, 0, 0);
            }
        }
    }

    pub fn request_uninstall() {
        let tid = HOOK_THREAD_ID.load(Ordering::SeqCst);
        if tid != 0 {
            // SAFETY: `tid` belongs to our dedicated hook thread.
            unsafe {
                PostThreadMessageW(tid, WM_APP_HOOK_UNINSTALL, 0, 0);
            }
        }
    }

    /// Install both hooks on the dedicated hook thread. A half-installed
    /// pair is rolled back so the lock is never mouse-only.
    fn install_on_hook_thread() -> bool {
        if is_installed() {
            return true;
        }
        // SAFETY: plain module-handle query and LL hook install on this
        // dedicated message-loop thread.
        let module = unsafe { GetModuleHandleW(std::ptr::null()) };
        let mouse = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), module, 0) };
        if mouse.is_null() {
            let err = unsafe { GetLastError() };
            tracing::warn!(
                error_code = err,
                "computer overlay input lock: SetWindowsHookExW(WH_MOUSE_LL) failed"
            );
            return false;
        }
        let keyboard = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), module, 0) };
        if keyboard.is_null() {
            let err = unsafe { GetLastError() };
            unsafe {
                UnhookWindowsHookEx(mouse);
            }
            tracing::warn!(
                error_code = err,
                "computer overlay input lock: SetWindowsHookExW(WH_KEYBOARD_LL) failed"
            );
            return false;
        }
        MOUSE_HOOK.store(mouse as usize, Ordering::SeqCst);
        KEY_HOOK.store(keyboard as usize, Ordering::SeqCst);
        true
    }

    /// Unhook both hooks on the dedicated hook thread.
    fn uninstall_on_hook_thread() {
        for slot in [&MOUSE_HOOK, &KEY_HOOK] {
            let hook = slot.swap(0, Ordering::SeqCst);
            if hook != 0 {
                // SAFETY: handles returned by SetWindowsHookExW on this thread.
                unsafe {
                    UnhookWindowsHookEx(hook as Hhook);
                }
            }
        }
    }

    unsafe fn process_integrity_level(process: Handle) -> Option<u32> {
        let mut token: Handle = std::ptr::null_mut();
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 || token.is_null() {
            return None;
        }
        let mut needed: u32 = 0;
        GetTokenInformation(
            token,
            TOKEN_INTEGRITY_LEVEL,
            std::ptr::null_mut(),
            0,
            &mut needed,
        );
        if needed < std::mem::size_of::<SidAndAttributes>() as u32 {
            CloseHandle(token);
            return None;
        }
        let mut buf = vec![0u8; needed as usize];
        let ok = GetTokenInformation(
            token,
            TOKEN_INTEGRITY_LEVEL,
            buf.as_mut_ptr().cast::<c_void>(),
            needed,
            &mut needed,
        );
        CloseHandle(token);
        if ok == 0 {
            return None;
        }
        let label = std::ptr::read_unaligned(buf.as_ptr().cast::<SidAndAttributes>());
        if label.sid.is_null() {
            return None;
        }
        let count_ptr = GetSidSubAuthorityCount(label.sid);
        if count_ptr.is_null() || *count_ptr == 0 {
            return None;
        }
        let rid_ptr = GetSidSubAuthority(label.sid, u32::from(*count_ptr - 1));
        if rid_ptr.is_null() {
            None
        } else {
            Some(*rid_ptr)
        }
    }

    /// Warn once per lock episode if the foreground window runs at a
    /// higher integrity level than this overlay process (UIPI blocks
    /// lower-IL low-level hooks from intercepting elevated windows).
    pub fn check_uipi_once() {
        if UIPI_WARNED.load(Ordering::Relaxed) {
            return;
        }
        // SAFETY: plain read-only token/window queries on Win32 handles
        // that are properly closed before returning.
        unsafe {
            let fg = GetForegroundWindow();
            if fg.is_null() {
                LAST_CHECKED_FG_PID.store(0, Ordering::Relaxed);
                return;
            }
            let mut fg_pid: u32 = 0;
            GetWindowThreadProcessId(fg, &mut fg_pid);
            if fg_pid == 0 || fg_pid == std::process::id() {
                LAST_CHECKED_FG_PID.store(0, Ordering::Relaxed);
                return;
            }
            if LAST_CHECKED_FG_PID.load(Ordering::Relaxed) == fg_pid {
                return;
            }
            let Some(self_il) = process_integrity_level(GetCurrentProcess()) else {
                return;
            };
            let fg_proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, fg_pid);
            if fg_proc.is_null() {
                let err = GetLastError();
                LAST_CHECKED_FG_PID.store(fg_pid, Ordering::Relaxed);
                // ERROR_ACCESS_DENIED (5) also commonly indicates elevated target.
                if err == 5 && !UIPI_WARNED.swap(true, Ordering::Relaxed) {
                    tracing::warn!(
                        fg_pid,
                        self_il,
                        "computer overlay input lock: foreground window process is inaccessible (likely higher UIPI integrity level); low-level hooks cannot block input to elevated windows"
                    );
                }
                return;
            }
            let fg_il = process_integrity_level(fg_proc);
            CloseHandle(fg_proc);
            LAST_CHECKED_FG_PID.store(fg_pid, Ordering::Relaxed);
            if let Some(fg_il) = fg_il {
                if fg_il > self_il && !UIPI_WARNED.swap(true, Ordering::Relaxed) {
                    tracing::warn!(
                        fg_pid,
                        self_il,
                        fg_il,
                        "computer overlay input lock: foreground window runs at higher integrity level (UIPI); low-level hooks cannot block input to elevated windows"
                    );
                }
            }
        }
    }

    fn call_next(slot: &AtomicUsize, code: i32, w_param: usize, l_param: isize) -> isize {
        // SAFETY: the handle comes from our own install while the
        // hook is live; `0` (mid-uninstall) is passed as null,
        // which CallNextHookEx tolerates for these procs.
        unsafe { CallNextHookEx(slot.load(Ordering::SeqCst) as Hhook, code, w_param, l_param) }
    }

    unsafe extern "system" fn mouse_proc(code: i32, w_param: usize, l_param: isize) -> isize {
        if code != HC_ACTION || l_param == 0 || !STATE.active.load(Ordering::SeqCst) {
            return call_next(&MOUSE_HOOK, code, w_param, l_param);
        }
        // SAFETY: for a LL mouse hook with `code == HC_ACTION` the
        // system guarantees `lParam` points at an
        // `MSLLHOOKSTRUCT` valid for the duration of this call.
        let info = unsafe { &*(l_param as *const MsllHookStruct) };
        let injected = info.flags & LLMHF_INJECTED != 0;
        let (pill, close, approval_allow, approval_deny) = STATE.rects();
        if lock_allows_mouse(
            injected,
            w_param == WM_MOUSEMOVE,
            (info.pt.x, info.pt.y),
            pill,
            close,
            approval_allow,
            approval_deny,
        ) {
            call_next(&MOUSE_HOOK, code, w_param, l_param)
        } else {
            1 // swallow: returning nonzero suppresses the event
        }
    }

    unsafe extern "system" fn keyboard_proc(code: i32, w_param: usize, l_param: isize) -> isize {
        if code != HC_ACTION || l_param == 0 || !STATE.active.load(Ordering::SeqCst) {
            return call_next(&KEY_HOOK, code, w_param, l_param);
        }
        // SAFETY: for a LL keyboard hook with `code == HC_ACTION`
        // the system guarantees `lParam` points at a
        // `KBDLLHOOKSTRUCT` valid for the duration of this call.
        let info = unsafe { &*(l_param as *const KbdLlHookStruct) };
        let injected = info.flags & LLKHF_INJECTED != 0;
        let is_up = w_param == WM_KEYUP || w_param == WM_SYSKEYUP;
        let is_down = w_param == WM_KEYDOWN || w_param == WM_SYSKEYDOWN;
        match classify_key_event(injected, info.vk_code, is_up, is_down) {
            KeyLockAction::Pass => call_next(&KEY_HOOK, code, w_param, l_param),
            KeyLockAction::Swallow => 1,
            KeyLockAction::EmergencyTakeover => {
                let hwnd = PILL_HWND.load(Ordering::Relaxed);
                if hwnd != 0 {
                    // Non-blocking queue post to the UI thread pill window.
                    unsafe {
                        PostMessageW(hwnd as Hwnd, WM_APP_EMERGENCY_TAKEOVER, 0, 0);
                    }
                }
                1
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> MonitorRect {
        MonitorRect {
            left,
            top,
            right,
            bottom,
        }
    }

    // Pill and × rects shaped like the real placement on a
    // 1920x1080 monitor (100 px margins kept for round numbers).
    fn pill() -> MonitorRect {
        rect(872, 1032, 1048, 1068)
    }

    fn close() -> MonitorRect {
        rect(1872, 12, 1908, 48)
    }

    // Approval-card buttons for a card placed at (500, 400):
    // allow = card + (12, 84)..(166, 112), deny = card +
    // (174, 84)..(328, 112) (see the `approval` module layout).
    fn approval_allow() -> MonitorRect {
        rect(512, 484, 666, 512)
    }

    fn approval_deny() -> MonitorRect {
        rect(674, 484, 828, 512)
    }

    #[test]
    fn injected_mouse_always_passes() {
        assert!(lock_allows_mouse(
            true,
            false,
            (0, 0),
            Some(pill()),
            Some(close()),
            None,
            None
        ));
        assert!(lock_allows_mouse(
            true,
            false,
            (0, 0),
            None,
            None,
            None,
            None
        ));
    }

    #[test]
    fn hardware_mouse_passes_on_pill_and_close() {
        assert!(lock_allows_mouse(
            false,
            false,
            (960, 1050),
            Some(pill()),
            Some(close()),
            None,
            None
        ));
        assert!(lock_allows_mouse(
            false,
            false,
            (1890, 30),
            Some(pill()),
            Some(close()),
            None,
            None
        ));
        // Rect origins are inclusive, far edges exclusive (RECT);
        // with 0 px slop, no pixel outside the rect passes.
        assert!(lock_allows_mouse(
            false,
            false,
            (872, 1032),
            Some(pill()),
            None,
            None,
            None
        ));
        assert!(lock_allows_mouse(
            false,
            false,
            (1047, 1067),
            Some(pill()),
            None,
            None,
            None
        ));
        assert!(!lock_allows_mouse(
            false,
            false,
            (1048, 1068),
            Some(pill()),
            None,
            None,
            None
        ));
    }

    #[test]
    fn hardware_mouse_outside_buttons_is_swallowed() {
        assert!(!lock_allows_mouse(
            false,
            false,
            (960, 540),
            Some(pill()),
            Some(close()),
            None,
            None
        ));
        assert!(!lock_allows_mouse(
            false,
            false,
            (0, 0),
            Some(pill()),
            Some(close()),
            None,
            None
        ));
        assert!(!lock_allows_mouse(
            false,
            false,
            (1919, 1079),
            Some(pill()),
            Some(close()),
            None,
            None
        ));
    }

    #[test]
    fn hardware_mouse_has_zero_slop_at_rect_edges() {
        // 1 px outside any edge is swallowed (0 px slop).
        assert!(lock_allows_mouse(
            false,
            false,
            (872, 1050),
            Some(pill()),
            None,
            None,
            None
        ));
        assert!(!lock_allows_mouse(
            false,
            false,
            (871, 1050),
            Some(pill()),
            None,
            None,
            None
        ));
        // Right edge: `right` stays exclusive.
        assert!(lock_allows_mouse(
            false,
            false,
            (1047, 1050),
            Some(pill()),
            None,
            None,
            None
        ));
        assert!(!lock_allows_mouse(
            false,
            false,
            (1048, 1050),
            Some(pill()),
            None,
            None,
            None
        ));
        // Top edge of the ×, and 1 px above it.
        assert!(lock_allows_mouse(
            false,
            false,
            (1890, 12),
            None,
            Some(close()),
            None,
            None
        ));
        assert!(!lock_allows_mouse(
            false,
            false,
            (1890, 11),
            None,
            Some(close()),
            None,
            None
        ));
    }

    #[test]
    fn hidden_pill_never_passes_but_visible_close_does() {
        // Pill hidden (holder None / lock rects cleared): clicks
        // where the pill would sit are swallowed like anywhere
        // else, while the × stays clickable.
        assert!(!lock_allows_mouse(
            false,
            false,
            (960, 1050),
            None,
            Some(close()),
            None,
            None
        ));
        assert!(lock_allows_mouse(
            false,
            false,
            (1890, 30),
            None,
            Some(close()),
            None,
            None
        ));
        assert!(!lock_allows_mouse(
            false,
            false,
            (1890, 30),
            Some(pill()),
            None,
            None,
            None
        ));
        assert!(!lock_allows_mouse(
            false,
            false,
            (960, 1050),
            None,
            None,
            None,
            None
        ));
    }

    #[test]
    fn keyboard_passes_only_when_injected() {
        assert!(lock_allows_key(true));
        assert!(!lock_allows_key(false));
    }

    #[test]
    fn modifier_key_ups_pass_while_key_downs_swallow() {
        for vk in [
            VK_SHIFT,
            VK_LSHIFT,
            VK_RSHIFT,
            VK_CONTROL,
            VK_LCONTROL,
            VK_RCONTROL,
            VK_MENU,
            VK_LMENU,
            VK_RMENU,
            VK_LWIN,
            VK_RWIN,
        ] {
            assert_eq!(
                classify_key_event(false, vk, true, false),
                KeyLockAction::Pass,
                "modifier keyup {vk:#x} must pass"
            );
            assert_eq!(
                classify_key_event(false, vk, false, true),
                KeyLockAction::Swallow,
                "modifier keydown {vk:#x} must swallow"
            );
        }
        // Non-modifier keyup swallows.
        assert_eq!(
            classify_key_event(false, 0x41, true, false),
            KeyLockAction::Swallow
        );
    }

    #[test]
    fn hardware_esc_triggers_emergency_takeover_while_injected_passes() {
        assert_eq!(
            classify_key_event(false, VK_ESCAPE, false, true),
            KeyLockAction::EmergencyTakeover
        );
        assert_eq!(
            classify_key_event(false, VK_ESCAPE, true, false),
            KeyLockAction::Swallow
        );
        // Injected Esc from the bot passes untouched.
        assert_eq!(
            classify_key_event(true, VK_ESCAPE, false, true),
            KeyLockAction::Pass
        );
    }

    #[test]
    fn hardware_mouse_passes_on_visible_approval_buttons() {
        // Card visible: both buttons are in the pass-list, so the
        // hardware pointer can reach them while the lock is on —
        // even with the pill hidden (holder None).
        assert!(lock_allows_mouse(
            false,
            false,
            (589, 498),
            None,
            None,
            Some(approval_allow()),
            Some(approval_deny())
        ));
        assert!(lock_allows_mouse(
            false,
            false,
            (751, 498),
            None,
            None,
            Some(approval_allow()),
            Some(approval_deny())
        ));
        // Zero slop: 1 px left of the button is swallowed.
        assert!(lock_allows_mouse(
            false,
            false,
            (512, 498),
            None,
            None,
            Some(approval_allow()),
            None
        ));
        assert!(!lock_allows_mouse(
            false,
            false,
            (511, 498),
            None,
            None,
            Some(approval_allow()),
            None
        ));
        // The card body above the buttons stays swallowed: only
        // the button rects (plus slop) pass, not the whole card.
        assert!(!lock_allows_mouse(
            false,
            false,
            (589, 450),
            None,
            None,
            Some(approval_allow()),
            Some(approval_deny())
        ));
    }

    #[test]
    fn hidden_approval_card_passes_no_hardware_mouse() {
        // Card hidden (rects None): clicks where the buttons would
        // sit are swallowed like anywhere else under the lock.
        assert!(!lock_allows_mouse(
            false,
            false,
            (589, 498),
            None,
            None,
            None,
            None
        ));
        assert!(!lock_allows_mouse(
            false,
            false,
            (751, 498),
            Some(pill()),
            Some(close()),
            None,
            None
        ));
        // Injected events still pass everywhere, card or not.
        assert!(lock_allows_mouse(
            true,
            false,
            (589, 498),
            None,
            None,
            None,
            None
        ));
    }

    #[test]
    fn hardware_mouse_move_passes_outside_buttons() {
        // "hareket açık, tıklama kısıtlı": a hardware WM_MOUSEMOVE
        // (`is_move = true`) passes everywhere, button rects or not.
        assert!(lock_allows_mouse(
            false,
            true,
            (960, 540),
            Some(pill()),
            Some(close()),
            None,
            None
        ));
        assert!(lock_allows_mouse(
            false,
            true,
            (0, 0),
            None,
            None,
            None,
            None
        ));
        // Even over a hidden pill's old spot a move passes (it acts
        // on nothing; only the pass-list clicks stay restricted).
        assert!(lock_allows_mouse(
            false,
            true,
            (960, 1050),
            None,
            None,
            None,
            None
        ));
    }

    #[test]
    fn hardware_mouse_wheel_outside_buttons_is_swallowed() {
        // WM_MOUSEWHEEL (0x020A) is not a move: the hook passes
        // `is_move = false` for it, so a wheel event outside the
        // button rects is swallowed like a click there. (This is
        // the `is_move = false` rect-outside shape, named for the
        // wheel case it represents at the hook boundary.)
        assert!(!lock_allows_mouse(
            false,
            false,
            (960, 540),
            Some(pill()),
            Some(close()),
            None,
            None
        ));
        assert!(!lock_allows_mouse(
            false,
            false,
            (960, 540),
            None,
            None,
            None,
            None
        ));
    }

    #[test]
    fn injected_mouse_move_still_passes() {
        // Injected moves passed before and still do (both arms of
        // `injected || is_move` admit them).
        assert!(lock_allows_mouse(
            true,
            true,
            (0, 0),
            None,
            None,
            None,
            None
        ));
        assert!(lock_allows_mouse(
            true,
            true,
            (960, 540),
            Some(pill()),
            Some(close()),
            None,
            None
        ));
    }

    #[test]
    fn slop_constant_is_zero_px() {
        assert_eq!(LOCK_SLOP_PX, 0);
    }
}
