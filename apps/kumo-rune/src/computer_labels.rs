//! The one dictionary for computer-use wording (U1 slice): mode, permission,
//! browser profile, CAPTCHA policy, VM placement, session state, frame
//! freshness and the action buttons. Every surface (the Bot tab picker,
//! the right panel's Bilgisayar card, the future overlay and rail badge)
//! reads its visible text here; a label typed twice is the bug this file
//! exists to prevent.
//!
//! Banned synonyms ("Bırak", "Take over", "Hand back", "Kontrol al"):
//! the takeover pair is "Devral" / "Ajana geri ver" everywhere, and the
//! unit test at the bottom keeps the old names out of the dictionary.
//!
//! Frame freshness thresholds (3 s slow, 10 s disconnected) and the 2 fps
//! poll are backend session policy, not label text: the labels only say
//! what the session layer reports ("Son kare N sn önce").

use kumo_proto::{
    BrowserProfileKind, CaptchaPolicy, ComputerMode, ComputerPermissionLevel, VmPlacement,
};

/// Mode pick text. "Bilgisayarım" is the host machine, "Sanal Makine" the
/// isolated VM; both are nouns the user picks, not states.
pub(crate) fn mode_label(mode: ComputerMode) -> &'static str {
    match mode {
        ComputerMode::Off => "Kapalı",
        ComputerMode::Browser => "Tarayıcı",
        ComputerMode::Computer => "Bilgisayarım",
        ComputerMode::Vm => "Sanal Makine",
    }
}

/// Permission-level text. "Önce sor" (not the bare imperative "Sor") reads
/// as an offer, in line with the other two level names.
pub(crate) fn permission_label(level: ComputerPermissionLevel) -> &'static str {
    match level {
        ComputerPermissionLevel::Rahat => "Rahat",
        ComputerPermissionLevel::Sor => "Önce sor",
        ComputerPermissionLevel::Siki => "Sıkı",
    }
}

/// Browser-profile text. The possessive in "Gerçek profilim" is deliberate:
/// the line names whose profile it is, since the bot may be driving it.
pub(crate) fn profile_label(kind: BrowserProfileKind) -> &'static str {
    match kind {
        BrowserProfileKind::Isolated => "İzole profil",
        BrowserProfileKind::Real => "Gerçek profilim",
    }
}

/// CAPTCHA policy text ("Bana devret" is handing the challenge to the user).
pub(crate) fn captcha_label(policy: CaptchaPolicy) -> &'static str {
    match policy {
        CaptchaPolicy::Try => "Bot denesin",
        CaptchaPolicy::Handback => "Bana devret",
        CaptchaPolicy::Never => "Hiç dokunma",
    }
}

/// VM placement names (the Bot tab shows them as one read-only line until
/// the placement picker lands).
pub(crate) fn vm_placement_label(placement: VmPlacement) -> &'static str {
    match placement {
        VmPlacement::Local => "Bu makinede",
        VmPlacement::Vps => "Kendi VPS'im",
        VmPlacement::Cloud => "Bulut",
    }
}

/// Session state as the card and (next slice) the overlay/rail badge show it.
/// Local enum until the session backend ships its own type; the labels are
/// already final so the surface never has to rename a state later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ComputerSessionState {
    #[default]
    Off,
    Starting,
    Ready,
    BotDriving,
    UserDriving,
    BotWaiting,
    LoginPending,
    ApprovalPending,
    Stopped,
    Disconnected,
    NoDriver,
}

impl ComputerSessionState {
    /// Whether this state has a picture to show. An off, stopped,
    /// disconnected or driverless session has no frame area at all; the
    /// card must not draw an empty preview for it.
    pub(crate) fn shows_frame(self) -> bool {
        matches!(
            self,
            Self::Starting
                | Self::Ready
                | Self::BotDriving
                | Self::UserDriving
                | Self::BotWaiting
                | Self::LoginPending
                | Self::ApprovalPending
        )
    }
}

pub(crate) fn session_state_label(state: ComputerSessionState) -> &'static str {
    match state {
        ComputerSessionState::Off => "Kapalı",
        ComputerSessionState::Starting => "Başlatılıyor…",
        ComputerSessionState::Ready => "Hazır",
        ComputerSessionState::BotDriving => "Bot sürüyor",
        ComputerSessionState::UserDriving => "Sen sürüyorsun",
        ComputerSessionState::BotWaiting => "Bot bekliyor",
        ComputerSessionState::LoginPending => "Giriş bekliyor",
        ComputerSessionState::ApprovalPending => "Onay bekliyor",
        ComputerSessionState::Stopped => "Durduruldu",
        ComputerSessionState::Disconnected => "Bağlantı koptu",
        ComputerSessionState::NoDriver => "Sürücü yok",
    }
}

/// Freshness of the last screen frame. `Stale` carries the age in seconds;
/// the backend decides when a frame turns stale (3 s slow, 10 s disconnected).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ComputerFrameState {
    #[default]
    Waiting,
    Live,
    Stale {
        seconds: u64,
    },
    Failed,
}

/// Frame line text. "canlı" stays lowercase: it is a status word inside a
/// row ("Kare   canlı"), not a sentence.
pub(crate) fn frame_label(frame: ComputerFrameState) -> String {
    match frame {
        ComputerFrameState::Waiting => "İlk kare bekleniyor…".to_string(),
        ComputerFrameState::Live => "canlı".to_string(),
        ComputerFrameState::Stale { seconds } => format!("Son kare {seconds} sn önce"),
        ComputerFrameState::Failed => "Kare çözülemedi".to_string(),
    }
}

/// Action button labels (no "Bırak", no "Take over", no "Hand back",
/// no "Kontrol al"). The card draws none of them yet: the session backend
/// and its handlers land in the next slice, and a button without a handler
/// would be fake function.
pub(crate) mod button {
    pub(crate) const TAKE_OVER: &str = "Devral";
    pub(crate) const HAND_BACK: &str = "Ajana geri ver";
    pub(crate) const STOP: &str = "Durdur";
    pub(crate) const RETRY: &str = "Yeniden dene";
    pub(crate) const RESTART: &str = "Yeniden başlat";
    pub(crate) const OPEN_SCREEN: &str = "Ekranı aç";
    pub(crate) const LOGIN_DONE: &str = "Girişi tamamladım";
    pub(crate) const CANCEL: &str = "Vazgeç";
    pub(crate) const SEND_AND_FILL: &str = "Gönder ve doldur";

    /// Every action label a surface may render, in the order the session
    /// card introduces them.
    pub(crate) const ALL: [&str; 9] = [
        OPEN_SCREEN,
        TAKE_OVER,
        HAND_BACK,
        STOP,
        LOGIN_DONE,
        SEND_AND_FILL,
        RETRY,
        RESTART,
        CANCEL,
    ];
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn mode_labels() -> Vec<&'static str> {
        [
            ComputerMode::Off,
            ComputerMode::Browser,
            ComputerMode::Computer,
            ComputerMode::Vm,
        ]
        .into_iter()
        .map(mode_label)
        .collect()
    }

    fn permission_labels() -> Vec<&'static str> {
        [
            ComputerPermissionLevel::Rahat,
            ComputerPermissionLevel::Sor,
            ComputerPermissionLevel::Siki,
        ]
        .into_iter()
        .map(permission_label)
        .collect()
    }

    fn profile_labels() -> Vec<&'static str> {
        [BrowserProfileKind::Isolated, BrowserProfileKind::Real]
            .into_iter()
            .map(profile_label)
            .collect()
    }

    fn captcha_labels() -> Vec<&'static str> {
        [
            CaptchaPolicy::Try,
            CaptchaPolicy::Handback,
            CaptchaPolicy::Never,
        ]
        .into_iter()
        .map(captcha_label)
        .collect()
    }

    fn placement_labels() -> Vec<&'static str> {
        [VmPlacement::Local, VmPlacement::Vps, VmPlacement::Cloud]
            .into_iter()
            .map(vm_placement_label)
            .collect()
    }

    fn session_labels() -> Vec<&'static str> {
        [
            ComputerSessionState::Off,
            ComputerSessionState::Starting,
            ComputerSessionState::Ready,
            ComputerSessionState::BotDriving,
            ComputerSessionState::UserDriving,
            ComputerSessionState::BotWaiting,
            ComputerSessionState::LoginPending,
            ComputerSessionState::ApprovalPending,
            ComputerSessionState::Stopped,
            ComputerSessionState::Disconnected,
            ComputerSessionState::NoDriver,
        ]
        .into_iter()
        .map(session_state_label)
        .collect()
    }

    fn frame_labels() -> Vec<String> {
        [
            ComputerFrameState::Waiting,
            ComputerFrameState::Live,
            ComputerFrameState::Stale { seconds: 4 },
            ComputerFrameState::Failed,
        ]
        .into_iter()
        .map(frame_label)
        .collect()
    }

    fn assert_unique(group: &str, labels: &[&str]) {
        let mut seen = HashSet::new();
        for label in labels {
            assert!(!label.is_empty(), "{group} has an empty label");
            assert!(seen.insert(*label), "{group} repeats the label {label}");
        }
    }

    #[test]
    fn every_group_is_non_empty_and_unique() {
        assert_unique("mode", &mode_labels());
        assert_unique("permission", &permission_labels());
        assert_unique("profile", &profile_labels());
        assert_unique("captcha", &captcha_labels());
        assert_unique("vm placement", &placement_labels());
        assert_unique("session state", &session_labels());
        let frames = frame_labels();
        let frames_ref: Vec<&str> = frames.iter().map(String::as_str).collect();
        assert_unique("frame", &frames_ref);
        assert_unique("button", &button::ALL);
        assert_eq!(mode_labels().len(), 4, "every mode has a label");
        assert_eq!(
            session_labels().len(),
            11,
            "every session state has a label"
        );
        assert_eq!(button::ALL.len(), 9, "every action has a label");
    }

    #[test]
    fn no_banned_synonym_survives_anywhere_in_the_dictionary() {
        // The takeover pair is Devral / Ajana geri ver. The old names are
        // banned outright: two names for one action teach nothing.
        const BANNED: [&str; 4] = ["Bırak", "Take over", "Hand back", "Kontrol al"];
        let mut all: Vec<String> = mode_labels()
            .into_iter()
            .chain(permission_labels())
            .chain(profile_labels())
            .chain(captcha_labels())
            .chain(placement_labels())
            .chain(session_labels())
            .map(str::to_string)
            .collect();
        all.extend(frame_labels());
        all.extend(button::ALL.iter().copied().map(str::to_string));
        for label in &all {
            let lowered = label.to_lowercase();
            for banned in BANNED {
                assert!(
                    !lowered.contains(&banned.to_lowercase()),
                    "label {label:?} carries the banned synonym {banned:?}"
                );
            }
        }
        assert!(
            all.iter().any(|label| label == "Devral"),
            "the takeover action is named Devral"
        );
        assert!(
            all.iter().any(|label| label == "Ajana geri ver"),
            "handing control back is named Ajana geri ver"
        );
    }

    #[test]
    fn frame_labels_say_freshness_in_plain_words() {
        assert_eq!(
            frame_label(ComputerFrameState::Waiting),
            "İlk kare bekleniyor…",
            "no frame yet is said, not drawn as an empty preview"
        );
        assert_eq!(frame_label(ComputerFrameState::Live), "canlı");
        assert_eq!(
            frame_label(ComputerFrameState::Stale { seconds: 4 }),
            "Son kare 4 sn önce",
            "staleness carries the real age"
        );
        assert_eq!(frame_label(ComputerFrameState::Failed), "Kare çözülemedi");
    }

    #[test]
    fn a_frame_area_exists_only_while_a_session_can_show_one() {
        for ended in [
            ComputerSessionState::Off,
            ComputerSessionState::Stopped,
            ComputerSessionState::Disconnected,
            ComputerSessionState::NoDriver,
        ] {
            assert!(!ended.shows_frame(), "{ended:?} must not own a frame area");
        }
        for active in [
            ComputerSessionState::Starting,
            ComputerSessionState::Ready,
            ComputerSessionState::BotDriving,
            ComputerSessionState::UserDriving,
            ComputerSessionState::BotWaiting,
            ComputerSessionState::LoginPending,
            ComputerSessionState::ApprovalPending,
        ] {
            assert!(active.shows_frame(), "{active:?} has a frame area");
        }
    }
}
