//! Per-poll live-avatar tick: target-bot selection and pose/state
//! computation with the Done-pulse edge.

use super::*;

impl AppState {
    /// Bots ticked live each poll: the selected bot, the busy bot,
    /// every bot with a pending approval, the bot whose avatar slot
    /// the pointer hovers (MausBot hover-gaze: hovering wakes an idle
    /// mascot), and any bot whose follow attention is still settling
    /// back to rest (deduped, selection first).
    fn tick_target_bot_ids(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let push = |id: &str, out: &mut Vec<String>| {
            if !out.iter().any(|x| x == id) {
                out.push(id.to_string());
            }
        };
        if let Some(id) = &self.selected_bot {
            push(id, &mut out);
        }
        if let Some(id) = &self.busy_bot {
            push(id, &mut out);
        }
        for a in &self.approvals {
            if a.status == ApprovalStatus::Pending {
                if let Some(id) = &a.bot_id {
                    push(id, &mut out);
                }
            }
        }
        if let Some(id) = &self.avatar_hover_bot {
            push(id, &mut out);
        }
        for (id, live) in &self.live_avatars {
            if live.follow().attention > 0.002 {
                push(id, &mut out);
            }
        }
        out
    }

    /// Strict on-avatar follow (user call 2026-12-11): the hovered
    /// bot keeps following only while the window pointer is over its
    /// slot box (+8pt tolerance). The MausBot 2x reach zone made the
    /// avatar track the pointer from anywhere in the panel. Outside
    /// the box (or no pointer / no known box) the hover clears and
    /// the follow spring eases the look back to rest on later ticks
    /// (the settling bot stays a tick target until it rests).
    fn sync_avatar_hover(&mut self) {
        let Some(id) = self.avatar_hover_bot.clone() else {
            return;
        };
        let keep = match (self.pointer_window, self.avatar_boxes.get(&id).copied()) {
            (Some((x, y)), Some((left, top, w, h))) => {
                let m = 8.0;
                x >= left - m && x <= left + w + m && y >= top - m && y <= top + h + m
            }
            _ => false,
        };
        if !keep {
            self.avatar_hover_bot = None;
        }
    }

    /// Advance live avatars one poll step. Called from poll_app only
    /// (never from view): view reads live_poses as-is. Ticks the selected
    /// bot, the busy bot, bots with pending approvals and the
    /// pointer-hovered bot; pointer gaze applies to the hovered bot
    /// only (left-panel rows; header/gutter/empty slots render still;
    /// root + slot handlers in
    /// main::view / bot_list::avatar_slot_pose store the window pointer
    /// and per-bot boxes; cleared when either is unknown). A
    /// Thinking/Working -> Idle edge stamps a 4 s Done pulse
    /// (avatar_done_until). Returns true only when a pose meaningfully
    /// changed (any field > 1e-3) or a (state, mood) spring is still
    /// blending, so an idle poll issues no view commit.
    pub fn tick_live_avatars(&mut self, now_secs: f64) -> bool {
        use crate::avatar::definition::AvatarMood;

        let dt = (now_secs - self.last_poll_secs).clamp(0.0, 0.1);
        self.refresh_preview_cache();
        self.last_poll_secs = now_secs;
        self.sync_avatar_hover();
        self.avatar_pop_at.retain(|_, t| now_secs - *t < 1.0);
        self.sync_reduced_motion_from_view();
        self.sync_photo_cache();
        let reduced = self.avatar_motion_off();
        // While an avatar is hovered the frame loop stays awake (see the
        // keep-alive at the end): every ticked pose commits then.
        let keep_alive =
            !reduced && self.avatar_hover_bot.is_some() && self.pointer_window.is_some();
        let mut any_changed = false;
        for bot_id in self.tick_target_bot_ids() {
            // Phase 1: derive state/mood/body from borrowed facts, in scopes
            // that drop the borrow before any map mutation. The poll used to
            // clone the whole BotProfile per tick target (photo data URLs
            // included) just to free the borrow for the inserts below.
            let Some(computed) = self
                .bots
                .iter()
                .find(|b| b.id == bot_id)
                .map(|bot| crate::bot_list::bot_avatar_state(bot, self))
            else {
                continue;
            };
            // Done pulse on the busy -> idle edge; re-derive so this
            // frame already renders Done.
            let prev_state = self.avatar_last_state.get(&bot_id).copied();
            let effective_state = if avatar_done_pulse(prev_state, computed) {
                self.avatar_done_until
                    .insert(bot_id.clone(), now_secs + 4.0);
                self.bots
                    .iter()
                    .find(|b| b.id == bot_id)
                    .map_or(computed, |bot| crate::bot_list::bot_avatar_state(bot, self))
            } else {
                computed
            };
            self.avatar_last_state
                .insert(bot_id.clone(), effective_state);
            let (body_id, mood) = match self.bots.iter().find(|b| b.id == bot_id) {
                Some(bot) => {
                    let body_id = if bot.appearance.body_id.is_empty() {
                        None
                    } else {
                        Some(bot.appearance.body_id.clone())
                    };
                    (body_id, AvatarMood::resolve(bot.appearance.mood.as_deref()))
                }
                None => continue,
            };
            let def = crate::avatar::definition::resolve_body(body_id.as_deref());
            // Take the avatar out to step it locally, then put it back.
            // Seed is per bot+body (WP-B new_for_bot contract).
            let mut live = self.live_avatars.remove(&bot_id).unwrap_or_else(|| {
                crate::avatar::live::LiveAvatar::new_for_bot(&bot_id, &def.id, mood, now_secs)
            });
            live.reduced_motion = reduced;
            // Follow runs on the left-panel rows (hover) and in the
            // appearance editor preview (its bot is seeded in
            // appearance_bot_id while the editor is open; user call
            // 2026-12-11): the chat/header avatars never move, and an
            // unhovered Idle bot rests still instead of wandering.
            let appearance_follow = self.appearance_bot_id.as_deref() == Some(bot_id.as_str())
                && match (self.pointer_window, self.avatar_boxes.get(&bot_id).copied()) {
                    (Some((x, y)), Some((l, t, w, h))) => {
                        x >= l - 8.0 && x <= l + w + 8.0 && y >= t - 8.0 && y <= t + h + 8.0
                    }
                    _ => false,
                };
            // Motion off — or the avatar-gaze preference off — also
            // stops the look: no pointer gaze is fed, so the follow
            // springs settle at rest instead of snapping over.
            let follows_pointer = !reduced
                && self.rune_prefs.avatar_gaze_enabled
                && (self.avatar_hover_bot.as_deref() == Some(bot_id.as_str()) || appearance_follow);
            live.idle_rest =
                effective_state == crate::avatar::motion::AvatarState::Idle && !follows_pointer;
            live.note_follow(follows_pointer, now_secs);
            live.pop_at = self.avatar_pop_at.get(&bot_id).copied();
            if follows_pointer {
                match (self.pointer_window, self.avatar_boxes.get(&bot_id).copied()) {
                    (Some(pointer), Some(box_)) => {
                        let gaze = live.gaze_for_pointer(&def, pointer, box_);
                        live.set_pointer_gaze(Some(gaze));
                    }
                    _ => live.clear_pointer(),
                }
            } else {
                live.clear_pointer();
            }
            let prev_pose = self.live_poses.get(&bot_id).copied();
            let pose = crate::bot_list::tick_live_avatar(
                &mut live,
                effective_state,
                mood,
                now_secs,
                dt as f32,
            );
            let changed = live.is_blending()
                || match &prev_pose {
                    None => true,
                    Some(prev) => pose_changed(prev, &pose),
                };
            // Store only poses that commit. live_poses is what the view
            // presents, so comparing the next tick against it measures
            // drift from the presented frame: a slow tail moving less
            // than EPS per poll still accumulates past EPS and commits.
            // (Replacing the stored pose every poll swallowed those
            // sub-EPS steps frame-to-frame and froze the tail.)
            if changed || keep_alive {
                self.live_poses.insert(bot_id.clone(), pose);
            }
            self.live_avatars.insert(bot_id, live);
            any_changed = any_changed || changed;
        }
        // Computer session/frame polls ride this same poll tick
        // (state/computer.rs): the İş panel's visibility and the
        // server cadences gate inside, so a hidden panel never
        // captures and a stopped poll never spins.
        self.tick_computer(now_secs);
        // The bot panel's audit list rides it too (only while the Bot
        // tab is open): the decisions a turn just made appear without
        // the user pressing Yenile.
        self.tick_computer_audit(now_secs);
        // While an avatar is hovered the frame loop stays awake
        // (MausBot wakes its mascot on hover): blink/breath need
        // frames even with the pointer still.
        if keep_alive {
            any_changed = true;
        }
        any_changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gaze_state(gaze_enabled: bool) -> AppState {
        let mut s = AppState::new();
        s.bots.push(kumo_proto::BotProfile {
            id: "bot-1".to_string(),
            name: "Alpha".to_string(),
            role: kumo_proto::BotRole::Primary,
            provider: kumo_proto::ProviderKind::OpenAiCompat,
            model: "demo-model".to_string(),
            base_url: None,
            provider_config: None,
            system_prompt: String::new(),
            is_primary: true,
            enabled_plugins: Vec::new(),
            max_delegation_depth: 1,
            appearance: kumo_proto::BotAppearance {
                body_id: "cloud".to_string(),
                hue: None,
                custom_color: None,
                mood: None,
                image_data_url: None,
            },
            computer: Default::default(),
            created_at: "2026-12-09T09:00:00".to_string(),
            updated_at: "2026-12-09T09:12:00".to_string(),
        });
        s.selected_bot = Some("bot-1".to_string());
        s.rune_prefs.avatar_gaze_enabled = gaze_enabled;
        // Hover the selected bot-1 with the pointer inside its slot,
        // right of centre (the state/tests.rs gaze geometry).
        s.avatar_boxes
            .insert("bot-1".to_string(), (100.0, 100.0, 52.0, 52.0));
        s.avatar_hover_bot = Some("bot-1".to_string());
        s.pointer_window = Some((150.0, 126.0));
        s
    }

    #[test]
    fn avatar_gaze_pref_gates_pointer_follow() {
        // Enabled: the hovered bot follows the pointer.
        let mut on = gaze_state(true);
        for i in 0..=20 {
            on.tick_live_avatars(40.0 + f64::from(i) * 0.05);
        }
        assert!(
            on.live_poses["bot-1"].gaze_x > 0.15,
            "gaze follows the pointer while enabled: {}",
            on.live_poses["bot-1"].gaze_x
        );

        // Disabled: no gaze is fed, so the look rests at zero even
        // while hovered (motion itself is untouched).
        let mut off = gaze_state(false);
        for i in 0..=20 {
            off.tick_live_avatars(40.0 + f64::from(i) * 0.05);
        }
        let pose = off.live_poses["bot-1"];
        assert_eq!(pose.gaze_x, 0.0, "no gaze while the preference is off");
        assert_eq!(pose.gaze_y, 0.0, "no gaze while the preference is off");
    }
}
