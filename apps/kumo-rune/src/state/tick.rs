//! Per-poll live-avatar tick: target-bot selection and pose/state
//! computation with the Done-pulse edge.

use super::*;

impl AppState {
    /// Bots ticked live each poll: the selected bot, the busy bot and
    /// every bot with a pending approval (deduped, selection first).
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
        out
    }

    /// Advance live avatars one poll step. Called from poll_app only
    /// (never from view): view reads live_poses as-is. Ticks the selected
    /// bot, the busy bot and bots with pending approvals; pointer gaze
    /// applies to the selected bot only (root + slot handlers in
    /// main::view / bot_list::avatar_slot_pose store the window pointer
    /// and per-bot boxes; cleared when either is unknown). A
    /// Thinking/Working -> Idle edge stamps a 4 s Done pulse
    /// (avatar_done_until). Returns true only when a pose meaningfully
    /// changed (any field > 1e-3) or a (state, mood) spring is still
    /// blending, so an idle poll issues no view commit.
    pub fn tick_live_avatars(&mut self, now_secs: f64) -> bool {
        use crate::avatar::definition::AvatarMood;

        let dt = (now_secs - self.last_poll_secs).clamp(0.0, 0.1);
        self.last_poll_secs = now_secs;
        self.sync_reduced_motion_from_view();
        self.sync_photo_cache();
        let reduced = self.effective_reduced_motion();
        let mut any_changed = false;
        for bot_id in self.tick_target_bot_ids() {
            let Some(bot) = self.bots.iter().find(|b| b.id == bot_id).cloned() else {
                continue;
            };
            // Done pulse on the busy -> idle edge; re-derive so this
            // frame already renders Done.
            let computed = crate::bot_list::bot_avatar_state(&bot, self);
            let prev_state = self.avatar_last_state.get(&bot_id).copied();
            let effective_state = if avatar_done_pulse(prev_state, computed) {
                self.avatar_done_until.insert(bot_id.clone(), now_secs + 4.0);
                crate::bot_list::bot_avatar_state(&bot, self)
            } else {
                computed
            };
            self.avatar_last_state.insert(bot_id.clone(), effective_state);
            let body_id = if bot.appearance.body_id.is_empty() {
                None
            } else {
                Some(bot.appearance.body_id.as_str())
            };
            let def = crate::avatar::definition::resolve_body(body_id);
            let mood = AvatarMood::resolve(bot.appearance.mood.as_deref());
            // Take the avatar out so tick_live_avatar can read &AppState
            // facts (bot_avatar_state) without a borrow conflict, then
            // put it back. Seed is per bot+body (WP-B new_for_bot contract).
            let mut live = self.live_avatars.remove(&bot_id).unwrap_or_else(|| {
                crate::avatar::live::LiveAvatar::new_for_bot(&bot_id, &def.id, mood, now_secs)
            });
            live.reduced_motion = reduced;
            if self.selected_bot.as_deref() == Some(bot_id.as_str()) {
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
            let pose =
                crate::bot_list::tick_live_avatar(&mut live, &bot, self, now_secs, dt as f32);
            let changed = live.is_blending()
                || match &prev_pose {
                    None => true,
                    Some(prev) => pose_changed(prev, &pose),
                };
            self.live_poses.insert(bot_id.clone(), pose);
            self.live_avatars.insert(bot_id, live);
            any_changed = any_changed || changed;
        }
        any_changed
    }
}
