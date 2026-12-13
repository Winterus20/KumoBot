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

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use super::MonitorRect;

/// Pointer slop (px) around the pill/×/approval-button rectangles:
/// hardware mouse events starting inside rect+slop pass the lock.
pub const LOCK_SLOP_PX: i32 = 4;
/// `LLMHF_INJECTED`: the mouse event was synthesized (SendInput).
pub const LLMHF_INJECTED: u32 = 0x0000_0001;
/// `LLKHF_INJECTED`: the keyboard event was synthesized.
pub const LLKHF_INJECTED: u32 = 0x0000_0010;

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
/// injected (synthesized) events do.
pub fn lock_allows_key(injected: bool) -> bool {
    injected
}

fn point_in_rect_with_slop(point: (i32, i32), rect: MonitorRect, slop: i32) -> bool {
    point.0 >= rect.left - slop
        && point.0 < rect.right + slop
        && point.1 >= rect.top - slop
        && point.1 < rect.bottom + slop
}

/// Lock state shared with the hook callbacks. Per-field atomics
/// only — no locks, no allocation — by design; a rect updated on
/// the UI thread while a callback reads it can tear across fields
/// for one event, which at worst misjudges a single input event
/// during a monitor change.
#[derive(Debug)]
struct LockState {
    active: AtomicBool,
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
        present.store(rect.is_some(), Ordering::SeqCst);
        if let Some(rect) = rect {
            left.store(rect.left, Ordering::SeqCst);
            top.store(rect.top, Ordering::SeqCst);
            right.store(rect.right, Ordering::SeqCst);
            bottom.store(rect.bottom, Ordering::SeqCst);
        }
    }

    fn read_one(
        present: &AtomicBool,
        left: &AtomicI32,
        top: &AtomicI32,
        right: &AtomicI32,
        bottom: &AtomicI32,
    ) -> Option<MonitorRect> {
        present.load(Ordering::SeqCst).then(|| MonitorRect {
            left: left.load(Ordering::SeqCst),
            top: top.load(Ordering::SeqCst),
            right: right.load(Ordering::SeqCst),
            bottom: bottom.load(Ordering::SeqCst),
        })
    }

    fn set_rects(
        &self,
        pill: Option<MonitorRect>,
        close: Option<MonitorRect>,
        approval_allow: Option<MonitorRect>,
        approval_deny: Option<MonitorRect>,
    ) {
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
    }

    fn rects(
        &self,
    ) -> (
        Option<MonitorRect>,
        Option<MonitorRect>,
        Option<MonitorRect>,
        Option<MonitorRect>,
    ) {
        (
            Self::read_one(
                &self.pill_present,
                &self.pill_left,
                &self.pill_top,
                &self.pill_right,
                &self.pill_bottom,
            ),
            Self::read_one(
                &self.close_present,
                &self.close_left,
                &self.close_top,
                &self.close_right,
                &self.close_bottom,
            ),
            Self::read_one(
                &self.approval_allow_present,
                &self.approval_allow_left,
                &self.approval_allow_top,
                &self.approval_allow_right,
                &self.approval_allow_bottom,
            ),
            Self::read_one(
                &self.approval_deny_present,
                &self.approval_deny_left,
                &self.approval_deny_top,
                &self.approval_deny_right,
                &self.approval_deny_bottom,
            ),
        )
    }
}

static STATE: LockState = LockState::new();
/// Set when one activation episode's hook install failed: the
/// lock stays off (and is not retried, and does not re-log) until
/// [`sync`] next sees the lock unwanted, which clears it.
static INSTALL_FAILED: AtomicBool = AtomicBool::new(false);

/// Reconcile the lock with the current holder/visibility: install
/// the hooks when the lock is wanted (holder is the bot), remove
/// them otherwise. Idempotent; called from the UI thread on every
/// overlay refresh. Install failure is logged once per activation
/// episode and leaves the desktop unlocked — the overlay windows
/// keep working without the lock.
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
    if STATE.active.load(Ordering::SeqCst) {
        return;
    }
    if is_installed() {
        STATE.active.store(true, Ordering::SeqCst);
        return;
    }
    if INSTALL_FAILED.load(Ordering::SeqCst) {
        return;
    }
    if install() {
        // Hooks are live from here on; the callbacks gate on
        // `active`, so events landing between install and this
        // store pass through (fail-open for one store's width).
        STATE.active.store(true, Ordering::SeqCst);
    } else {
        INSTALL_FAILED.store(true, Ordering::SeqCst);
        tracing::warn!(
            "computer overlay input lock: SetWindowsHookExW failed; \
             continuing without the input lock"
        );
    }
}

/// Remove the hooks and deactivate the lock. Idempotent and safe
/// on every exit path; process death alone would also make the OS
/// drop the hooks (fail-open).
pub fn uninstall() {
    STATE.active.store(false, Ordering::SeqCst);
    INSTALL_FAILED.store(false, Ordering::SeqCst);
    #[cfg(windows)]
    imp::uninstall();
}

#[cfg(windows)]
fn install() -> bool {
    imp::install()
}

#[cfg(not(windows))]
fn install() -> bool {
    false
}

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
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::{lock_allows_key, lock_allows_mouse, LLKHF_INJECTED, LLMHF_INJECTED, STATE};

    type Hhook = *mut c_void;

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

    static MOUSE_HOOK: AtomicUsize = AtomicUsize::new(0);
    static KEY_HOOK: AtomicUsize = AtomicUsize::new(0);

    /// `POINT` (winuser.h): two `LONG`s.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct PointLl {
        x: i32,
        y: i32,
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
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    }

    pub fn is_installed() -> bool {
        MOUSE_HOOK.load(Ordering::SeqCst) != 0 && KEY_HOOK.load(Ordering::SeqCst) != 0
    }

    /// Install both hooks. A half-installed pair is rolled back
    /// (the mouse hook is unhooked again) so the lock is never
    /// mouse-only by accident.
    pub fn install() -> bool {
        if is_installed() {
            return true;
        }
        // SAFETY: plain module-handle query for this process. For
        // the LL hooks the low-level callbacks run in the
        // installing process, so no hook DLL is needed; the exe
        // module handle (or null) is the conventional `hMod`.
        let module = unsafe { GetModuleHandleW(std::ptr::null()) };
        // SAFETY: hook procs are plain `extern "system"` fns with
        // the SDK `HOOKPROC` signature; thread id 0 = all desktop
        // threads, valid for these global-by-nature LL hooks.
        let mouse = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), module, 0) };
        if mouse.is_null() {
            return false;
        }
        // SAFETY: same as above.
        let keyboard = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), module, 0) };
        if keyboard.is_null() {
            // SAFETY: `mouse` is a handle just returned above.
            unsafe {
                UnhookWindowsHookEx(mouse);
            }
            return false;
        }
        MOUSE_HOOK.store(mouse as usize, Ordering::SeqCst);
        KEY_HOOK.store(keyboard as usize, Ordering::SeqCst);
        true
    }

    /// Unhook both hooks; either may already be gone (partial
    /// install, prior uninstall) — `0` handles are skipped.
    pub fn uninstall() {
        for slot in [&MOUSE_HOOK, &KEY_HOOK] {
            let hook = slot.swap(0, Ordering::SeqCst);
            if hook != 0 {
                // SAFETY: handles we stored from our own installs.
                unsafe {
                    UnhookWindowsHookEx(hook as Hhook);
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
        // Only `pt` and `flags` are read.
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
        // Only `flags` is read.
        let info = unsafe { &*(l_param as *const KbdLlHookStruct) };
        let injected = info.flags & LLKHF_INJECTED != 0;
        if lock_allows_key(injected) {
            call_next(&KEY_HOOK, code, w_param, l_param)
        } else {
            1 // swallow every hardware key event while locked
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
        // with 4 px slop the far corner passes up to (but not
        // including) right+slop / bottom+slop.
        assert!(lock_allows_mouse(
            false,
            false,
            (872, 1032),
            Some(pill()),
            None,
            None,
            None
        ));
        assert!(!lock_allows_mouse(
            false,
            false,
            (1052, 1072),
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
    fn hardware_mouse_slop_expands_both_rects_by_four_px() {
        // 4 px left of the pill passes, 5 px does not.
        assert!(lock_allows_mouse(
            false,
            false,
            (868, 1050),
            Some(pill()),
            None,
            None,
            None
        ));
        assert!(!lock_allows_mouse(
            false,
            false,
            (867, 1050),
            Some(pill()),
            None,
            None,
            None
        ));
        // Right edge: `right + slop` stays exclusive.
        assert!(lock_allows_mouse(
            false,
            false,
            (1051, 1050),
            Some(pill()),
            None,
            None,
            None
        ));
        assert!(!lock_allows_mouse(
            false,
            false,
            (1052, 1050),
            Some(pill()),
            None,
            None,
            None
        ));
        // Top edge of the ×, and just above it.
        assert!(lock_allows_mouse(
            false,
            false,
            (1890, 8),
            None,
            Some(close()),
            None,
            None
        ));
        assert!(!lock_allows_mouse(
            false,
            false,
            (1890, 7),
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
        // Slop applies to the card buttons too (4 px left passes,
        // 5 px does not).
        assert!(lock_allows_mouse(
            false,
            false,
            (508, 498),
            None,
            None,
            Some(approval_allow()),
            None
        ));
        assert!(!lock_allows_mouse(
            false,
            false,
            (507, 498),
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
    fn slop_constant_is_four_px() {
        assert_eq!(LOCK_SLOP_PX, 4);
    }
}
