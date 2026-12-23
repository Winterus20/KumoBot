use std::sync::{Arc, Mutex};

use super::*;

#[derive(Default)]
struct MockDriver {
    calls: Arc<Mutex<Vec<(String, Value)>>>,
    responses: Arc<Mutex<Vec<Result<Value, String>>>>,
    takeover_on_call: Option<usize>,
}

impl MockDriver {
    fn with_responses(responses: Vec<Result<Value, String>>) -> Self {
        Self {
            calls: Arc::new(Mutex::new(Vec::new())),
            responses: Arc::new(Mutex::new(responses)),
            takeover_on_call: None,
        }
    }

    fn calls(&self) -> Vec<(String, Value)> {
        self.calls.lock().unwrap().clone()
    }
}

#[async_trait]
impl RawDriverInvoker for MockDriver {
    async fn invoke_raw(&mut self, tool_name: &str, args: Value) -> Result<Value, String> {
        self.calls
            .lock()
            .unwrap()
            .push((tool_name.to_string(), args));
        let mut guard = self.responses.lock().unwrap();
        if guard.is_empty() {
            Ok(json!({
                "content": [{ "type": "text", "text": "ok" }],
                "isError": false
            }))
        } else {
            guard.remove(0)
        }
    }

    fn check_takeover(&self, tool_name: &str) -> Option<String> {
        if let Some(limit) = self.takeover_on_call {
            if self.calls.lock().unwrap().len() >= limit {
                return Some(format!(
                    "tool '{tool_name}' was not executed: user took control"
                ));
            }
        }
        None
    }
}

fn edge_window_state_payload(raw_rev: u64, snapshot_id: &str) -> Value {
    let md = format!(
        "window_id=132144 pid=7700 elements=100 snapshot_id={snapshot_id} ui_tree_revision={raw_rev}\n\n\
        - Window \"Edge\"\n\
          - [0] Button \"Minimize\"\n\
          - [1] Button \"Narakeet\nHas access to this site\"\n\
            - [97] Document \"X\" [value=\"https://x.com/\" id=RootWebArea]\n\
              - [98] Button \"12 Beğeni (scrolled)\"\n\
              - [99] Button \"Visible Post\"\n\
              - [100] Button \"Below Fold\"\n\
              - [101] Edit \"Şifre\""
    );
    json!({
        "content": [{ "type": "text", "text": md }],
        "structuredContent": {
            "pid": 7700,
            "window_id": 132144,
            "snapshot_id": snapshot_id,
            "ui_tree_revision": raw_rev,
            "window_bounds": { "x": 0, "y": 0, "width": 1920, "height": 1020 },
            "tree_format": "both",
            "tree_markdown": md,
            "elements": [
                {
                    "element_index": 0,
                    "element_token": format!("{snapshot_id}:0"),
                    "role": "Button",
                    "label": "Minimize",
                    "frame": { "x": 1748, "y": 0, "w": 58, "h": 50 }
                },
                {
                    "element_index": 1,
                    "element_token": format!("{snapshot_id}:1"),
                    "role": "Button",
                    "label": "Narakeet",
                    "frame": { "x": 880, "y": 95, "w": 80, "h": 28 }
                },
                {
                    "element_index": 97,
                    "element_token": format!("{snapshot_id}:97"),
                    "role": "Document",
                    "label": "X",
                    "frame": { "x": 0, "y": 143, "w": 1920, "h": 877 }
                },
                {
                    "element_index": 98,
                    "element_token": format!("{snapshot_id}:98"),
                    "role": "Button",
                    "label": "12 Beğeni",
                    "in_web_content": true,
                    "parent_index": 97,
                    "frame": { "x": 882, "y": 96, "w": 40, "h": 30 }
                },
                {
                    "element_index": 99,
                    "element_token": format!("{snapshot_id}:99"),
                    "role": "Button",
                    "label": "Visible Post",
                    "in_web_content": true,
                    "is_password": false,
                    "parent_index": 97,
                    "frame": { "x": 400, "y": 300, "w": 120, "h": 40 }
                },
                {
                    "element_index": 100,
                    "element_token": format!("{snapshot_id}:100"),
                    "role": "Button",
                    "label": "Below Fold",
                    "in_web_content": true,
                    "parent_index": 97,
                    "frame": { "x": 400, "y": 1150, "w": 120, "h": 40 }
                },
                {
                    "element_index": 101,
                    "element_token": format!("{snapshot_id}:101"),
                    "role": "Edit",
                    "label": "Şifre",
                    "in_web_content": true,
                    "parent_index": 97,
                    "is_password": false,
                    "frame": { "x": 400, "y": 400, "w": 200, "h": 36 }
                }
            ]
        },
        "isError": false
    })
}

/// One `list_windows` payload for the between-step predicate: the same
/// shape the driver publishes (a `windows` array in `structuredContent`).
fn window_list_payload(windows: Vec<Value>) -> Value {
    json!({
        "content": [{ "type": "text", "text": "windows" }],
        "structuredContent": { "windows": windows },
        "isError": false
    })
}

/// A `list_windows` entry in the shape the driver publishes: the per-window
/// record the sibling light probe reads (id, pid, title, class, tree
/// revision). The predicate must read this shape, not a simplified one it
/// could only have invented itself.
fn window_entry(pid: u32, window_id: i64, title: &str) -> Value {
    json!({
        "pid": pid,
        "window_id": window_id,
        "title": title,
        "class_name": "Chrome_WidgetWin_1",
        "ui_tree_revision": 1797123428894416u64,
    })
}

#[tokio::test]
async fn revision_maps_16_digit_ints_to_small_counters_and_accepts_int_or_string() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let raw1 = 1797123428894416u64;
    let raw2 = 1797123428899999u64;
    let mut driver = MockDriver::with_responses(vec![
        Ok(edge_window_state_payload(raw1, "s00000001")),
        Ok(json!({
            "content": [{ "type": "text", "text": "clicked" }],
            "isError": false
        })),
        Ok(edge_window_state_payload(raw2, "s00000002")),
        Ok(json!({
            "content": [{
                "type": "text",
                "text": format!("stale_revision: tree changed since {raw1} (now {raw2})")
            }],
            "structuredContent": {
                "error_code": "stale_revision",
                "previous_revision": raw1,
                "current_revision": raw2
            },
            "isError": true
        })),
    ]);

    let res1 = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 7700, "window_id": 132144 }),
        true,
    )
    .await
    .unwrap();
    assert_eq!(res1["structuredContent"]["ui_tree_revision"], 1);
    assert!(
        res1["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("ui_tree_revision=1"),
        "{}",
        res1["content"][0]["text"]
    );
    assert!(
        res1["structuredContent"].get("elements").is_none(),
        "elements stripped when caller asked for default markdown"
    );

    // Click using stringified small revision "1"
    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "click",
        json!({ "element_token": "s00000001:99", "ui_tree_revision": "1" }),
        true,
    )
    .await
    .unwrap();
    let sent_click = &driver.calls()[1].1;
    assert_eq!(sent_click["ui_tree_revision"], raw1);

    // Second read gets a new raw revision -> small counter 2
    let res2 = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 7700, "window_id": 132144 }),
        false,
    )
    .await
    .unwrap();
    assert_eq!(res2["structuredContent"]["ui_tree_revision"], 2);
    assert!(
        res2["structuredContent"]["elements"].is_array(),
        "elements retained for native gate when strip_injected_elements=false"
    );

    // Stale revision error rewrites 16-digit numbers back to 1 and 2
    let stale_res = execute_computer_tool(
        &mut state,
        &mut driver,
        "click",
        json!({ "element_token": "s00000002:99", "ui_tree_revision": 1 }),
        true,
    )
    .await
    .unwrap();
    let err_txt = stale_res["content"][0]["text"].as_str().unwrap();
    assert!(err_txt.contains("since 1 (now 2)"), "{err_txt}");
    assert_eq!(stale_res["structuredContent"]["previous_revision"], 1);
    assert_eq!(stale_res["structuredContent"]["current_revision"], 2);
}

#[tokio::test]
async fn content_only_skips_chrome_annotates_offscreen_and_blocks_toolbar_click() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![Ok(edge_window_state_payload(
        1797123428894416,
        "s00000005",
    ))]);

    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({
            "pid": 7700,
            "window_id": 132144,
            "content_only": true,
            "max_elements": 100
        }),
        true,
    )
    .await
    .unwrap();

    // KumoBot-only fields stripped, walk budget boosted before sending to driver
    let forwarded = &driver.calls()[0].1;
    assert!(forwarded.get("content_only").is_none());
    assert!(forwarded.get("exclude_offscreen").is_none());
    assert_eq!(forwarded["tree_format"], "both");
    assert!(forwarded["max_elements"].as_u64().unwrap() >= 1500);
    assert!(forwarded["timeout_ms"].as_u64().unwrap() >= 5000);

    let md = res["content"][0]["text"].as_str().unwrap();
    assert!(!md.contains("Narakeet"), "chrome bookmarks skipped: {md}");
    assert!(
        !md.contains("Has access to this site"),
        "wrapped chrome label continuation lines must also be skipped: {md}"
    );
    assert!(!md.contains("Minimize"), "chrome buttons skipped: {md}");
    assert!(md.contains("[97] Document"), "{md}");
    assert!(
        md.contains("[98] Button \"12 Beğeni (scrolled)\" [offscreen:above_toolbar]"),
        "{md}"
    );
    assert!(md.contains("[99] Button \"Visible Post\""), "{md}");
    assert!(
        md.contains("[100] Button \"Below Fold\" [offscreen:below]"),
        "{md}"
    );

    // Attempting to click s00000005:98 (above toolbar) must refuse BEFORE calling driver!
    let click_err = execute_computer_tool(
        &mut state,
        &mut driver,
        "click",
        json!({ "element_token": "s00000005:98" }),
        true,
    )
    .await
    .unwrap();
    assert_eq!(click_err["isError"], true);
    assert_eq!(
        click_err["structuredContent"]["error_code"],
        "element_obscured_by_chrome"
    );
    assert_eq!(click_err["structuredContent"]["suggested_scroll"], "up");
    assert_eq!(
        driver.calls().len(),
        1,
        "offscreen click never reached driver"
    );

    // Clicking below-fold s00000005:100 also refuses with suggested_scroll=down
    let below_err = execute_computer_tool(
        &mut state,
        &mut driver,
        "click",
        json!({ "element_token": "s00000005:100" }),
        true,
    )
    .await
    .unwrap();
    assert_eq!(below_err["isError"], true);
    assert_eq!(
        below_err["structuredContent"]["error_code"],
        "element_offscreen"
    );
    assert_eq!(below_err["structuredContent"]["suggested_scroll"], "down");
    assert_eq!(driver.calls().len(), 1);
}

#[tokio::test]
async fn foreground_unavailable_recovers_once_via_bring_to_front() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![
        Ok(edge_window_state_payload(1797123428894416, "s00000001")),
        Ok(json!({
            "content": [{ "type": "text", "text": "foreground_unavailable (actual foreground HWND 0x100d4)" }],
            "isError": true
        })),
        Ok(json!({
            "content": [{ "type": "text", "text": "brought to front" }],
            "isError": false
        })),
        Ok(json!({
            "content": [{ "type": "text", "text": "clicked foreground" }],
            "isError": false
        })),
    ]);

    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 7700, "window_id": 132144 }),
        true,
    )
    .await
    .unwrap();

    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "click",
        json!({ "pid": 7700, "window_id": 132144, "x": 385, "y": 696, "delivery_mode": "foreground" }),
        true,
    )
    .await
    .unwrap();

    assert_eq!(res["isError"], false);
    let calls = driver.calls();
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[1].0, "click");
    assert_eq!(calls[2].0, "bring_to_front");
    assert_eq!(calls[2].1["window_id"], 132144);
    assert_eq!(calls[3].0, "click");
}

#[tokio::test]
async fn scroll_repeat_escalates_on_background_unavailable_and_strips_custom_args() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![
        Ok(json!({
            "content": [{ "type": "text", "text": "background_unavailable: Chrome_WidgetWin_1 drops WM_VSCROLL" }],
            "isError": true
        })),
        Ok(json!({ "content": [{ "type": "text", "text": "scrolled fg 1" }], "isError": false })),
        Ok(json!({ "content": [{ "type": "text", "text": "scrolled fg 2" }], "isError": false })),
        Ok(json!({ "content": [{ "type": "text", "text": "scrolled fg 3" }], "isError": false })),
    ]);

    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "scroll",
        json!({
            "pid": 7700,
            "window_id": 132144,
            "direction": "down",
            "amount": 5,
            "repeat": 3,
            "delay_ms": 0,
            "foreground_fallback": true,
            "ui_tree_revision": 1
        }),
        true,
    )
    .await
    .unwrap();

    assert_eq!(res["isError"], false);
    assert_eq!(res["structuredContent"]["completed_repeats"], 3);
    assert_eq!(res["structuredContent"]["delivery_mode_used"], "foreground");

    let calls = driver.calls();
    assert_eq!(calls.len(), 4);
    for (_, args) in &calls {
        assert!(args.get("repeat").is_none());
        assert!(args.get("delay_ms").is_none());
        assert!(args.get("foreground_fallback").is_none());
    }
    assert!(calls[0].1.get("ui_tree_revision").is_some());
    assert!(calls[2].1.get("ui_tree_revision").is_none());
    assert_eq!(calls[2].1["delivery_mode"], "foreground");
}

#[tokio::test]
async fn batch_actions_enforces_allowlist_sensitive_form_takeover_and_observe() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![
        Ok(edge_window_state_payload(1797123428894416, "s00000001")),
        // Predicate probe before step 1: the window is there, so the batch
        // starts and calibrates its picture.
        Ok(window_list_payload(vec![window_entry(7700, 132144, "Edge")])),
        Ok(json!({ "content": [{ "type": "text", "text": "clicked" }], "isError": false })),
        // Probe before step 2: still there, still the same screen.
        Ok(window_list_payload(vec![window_entry(7700, 132144, "Edge")])),
        Ok(json!({ "content": [{ "type": "text", "text": "scrolled" }], "isError": false })),
        Ok(edge_window_state_payload(1797123428895555, "s00000002")),
    ]);

    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 7700, "window_id": 132144 }),
        true,
    )
    .await
    .unwrap();

    // Forbidden tool in batch is rejected upfront
    let bad_tool = execute_computer_tool(
        &mut state,
        &mut driver,
        "batch_actions",
        json!({
            "steps": [{ "tool": "run_script", "args": { "code": "calc" } }]
        }),
        true,
    )
    .await
    .unwrap();
    assert_eq!(bad_tool["isError"], true);
    assert_eq!(
        bad_tool["structuredContent"]["error_code"],
        "batch_tool_not_allowed"
    );
    assert_eq!(driver.calls().len(), 1);

    // Sensitive Turkish "Şifre" write in batch is refused before calling driver
    let pwd_err = execute_computer_tool(
        &mut state,
        &mut driver,
        "batch_actions",
        json!({
            "steps": [{
                "tool": "type_text",
                "args": { "element_token": "s00000001:101", "text": "secret" }
            }]
        }),
        true,
    )
    .await
    .unwrap();
    assert_eq!(pwd_err["isError"], true);
    assert!(pwd_err["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("sensitive/password"));
    assert_eq!(driver.calls().len(), 1);

    // Valid batch + observe_after returns small revision 2
    let ok_batch = execute_computer_tool(
        &mut state,
        &mut driver,
        "batch_actions",
        json!({
            "pid": 7700,
            "window_id": 132144,
            "delay_ms": 0,
            "observe_after": true,
            "steps": [
                { "tool": "click", "args": { "element_token": "s00000001:99" } },
                { "tool": "scroll", "args": { "direction": "down" } }
            ]
        }),
        true,
    )
    .await
    .unwrap();
    assert_eq!(ok_batch["isError"], false);
    assert_eq!(ok_batch["structuredContent"]["executed"], 2);
    assert_eq!(ok_batch["structuredContent"]["ui_tree_revision"], 2);

    // Takeover mid-batch stops execution immediately
    let mut takeover_driver = MockDriver::with_responses(vec![]);
    takeover_driver.takeover_on_call = Some(1);
    let stopped = execute_computer_tool(
        &mut state,
        &mut takeover_driver,
        "batch_actions",
        json!({
            "pid": 7700,
            "window_id": 132144,
            "delay_ms": 0,
            "steps": [
                { "tool": "scroll", "args": { "direction": "down" }, "repeat": 3 }
            ]
        }),
        true,
    )
    .await
    .unwrap();
    assert_eq!(stopped["isError"], true);
    // Only the scored action is counted: the between-step probe is a
    // enumeration, not an action, and it runs before the takeover is seen.
    let action_calls = takeover_driver
        .calls()
        .iter()
        .filter(|(name, _)| name != "list_windows")
        .count();
    assert_eq!(action_calls, 1, "no action after the takeover was seen");
}

/// `batch_actions` with `observe_after` ends with ONE observe read — the
/// batch's own post-state walk — which is screenshot-free by default and
/// marked `observed: true` so the dispatch gate can consume it instead of
/// taking a second walk.
#[tokio::test]
async fn batch_observe_after_is_one_screenshot_free_walk_and_marks_observed() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![
        Ok(edge_window_state_payload(1797123428894416, "s00000001")),
        Ok(json!({ "content": [{ "type": "text", "text": "clicked" }], "isError": false })),
        Ok(edge_window_state_payload(1797123428895555, "s00000002")),
    ]);
    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 7700, "window_id": 132144 }),
        true,
    )
    .await
    .unwrap();
    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "batch_actions",
        json!({
            "pid": 7700,
            "window_id": 132144,
            "delay_ms": 0,
            "observe_after": true,
            "steps": [{ "tool": "click", "args": { "element_token": "s00000001:99" } }]
        }),
        true,
    )
    .await
    .unwrap();
    assert_eq!(res["isError"], false);
    assert_eq!(res["structuredContent"]["executed"], 1);
    assert_eq!(
        res["structuredContent"]["observed"], true,
        "the gate consumes this read instead of walking again: {res}"
    );
    let calls = driver.calls();
    assert_eq!(calls.len(), 3, "seed + click + one observe read: {calls:?}");
    assert_eq!(calls[2].0, "get_window_state");
    assert_eq!(
        calls[2].1["include_screenshot"], false,
        "re-read default is screenshot-free: {:?}",
        calls[2].1
    );
    assert!(
        calls[2].1.get("max_image_dimension").is_none(),
        "no screenshot was asked for, so no downscale bound either: {:?}",
        calls[2].1
    );
    // The whole batch costs exactly one tree walk (its observe read).
    assert_eq!(
        state.last_read_cost(),
        ReadCostStats {
            full_tree_reads: 1,
            light_polls: 0,
        }
    );
}

/// A batch that did not ask for an observation (`observe_after: false`) carries
/// no `observed` marker and no revision: the gate then takes its own single
/// post-read. This is the opt-out path — observing is the default.
#[tokio::test]
async fn batch_with_observe_after_off_marks_nothing_observed() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![
        Ok(edge_window_state_payload(1797123428894416, "s00000001")),
        Ok(json!({ "content": [{ "type": "text", "text": "clicked" }], "isError": false })),
    ]);
    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 7700, "window_id": 132144 }),
        true,
    )
    .await
    .unwrap();
    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "batch_actions",
        json!({
            "pid": 7700,
            "window_id": 132144,
            "delay_ms": 0,
            "observe_after": false,
            "steps": [{ "tool": "click", "args": { "element_token": "s00000001:99" } }]
        }),
        true,
    )
    .await
    .unwrap();
    assert_eq!(res["isError"], false);
    assert!(res["structuredContent"].get("observed").is_none(), "{res}");
    assert!(res["structuredContent"].get("observation").is_none(), "{res}");
    // No observe read happened: the batch itself walks nothing.
    assert_eq!(state.last_read_cost().full_tree_reads, 0);
    assert_eq!(driver.calls().len(), 2, "seed + click, no observe read");
}

/// `observe_after` is on by default (batch only): the batch's own read is the
/// post-state read, so neither a second walk nor a follow-up
/// `get_window_state` is needed to see what happened.
#[tokio::test]
async fn batch_observes_by_default_without_a_second_walk() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![
        Ok(edge_window_state_payload(1797123428894416, "s00000001")),
        Ok(json!({ "content": [{ "type": "text", "text": "clicked" }], "isError": false })),
        Ok(edge_window_state_payload(1797123428895555, "s00000002")),
    ]);
    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 7700, "window_id": 132144 }),
        true,
    )
    .await
    .unwrap();
    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "batch_actions",
        // No `observe_after` key at all: the batch defaults to observing.
        json!({
            "pid": 7700,
            "window_id": 132144,
            "delay_ms": 0,
            "steps": [{ "tool": "click", "args": { "element_token": "s00000001:99" } }]
        }),
        true,
    )
    .await
    .unwrap();
    assert_eq!(res["isError"], false);
    assert_eq!(
        res["structuredContent"]["observed"], true,
        "the default must set the gate's consume-me marker: {res}"
    );
    assert_eq!(res["structuredContent"]["ui_tree_revision"], 2);
    let calls = driver.calls();
    assert_eq!(calls.len(), 3, "seed + click + one observe read: {calls:?}");
    assert_eq!(calls[2].0, "get_window_state");
    // Exactly one tree walk for the whole batch: its observe read.
    assert_eq!(
        state.last_read_cost(),
        ReadCostStats {
            full_tree_reads: 1,
            light_polls: 0,
        }
    );
}

/// (b) A window that is *readably* absent from the enumeration stops the batch:
/// the shape proves the driver publishes per-window records, so "not there"
/// is evidence. The batch still returns its partial result, the step it
/// stopped at, and a machine-readable reason, and still pays exactly one tree
/// walk (its own observe read).
#[tokio::test]
async fn batch_predicate_stops_before_a_step_whose_window_vanished() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![
        Ok(edge_window_state_payload(1797123428894416, "s00000001")),
        // Probe before step 1 calibrates the picture (the window is there).
        // The entry uses the `hwmd` alias the sibling light probe also reads.
        Ok(json!({
            "content": [{ "type": "text", "text": "windows" }],
            "structuredContent": { "windows": [{
                "pid": 7700,
                "hwmd": 132144,
                "title": "Edge",
                "class_name": "Chrome_WidgetWin_1"
            }] }
        })),
        Ok(json!({ "content": [{ "type": "text", "text": "clicked" }], "isError": false })),
        // Probe before step 2: a readable enumeration that no longer holds
        // the target — the window closed or the app moved to another window.
        Ok(window_list_payload(vec![window_entry(8800, 999, "Other")])),
        Ok(edge_window_state_payload(1797123428895555, "s00000002")),
    ]);
    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 7700, "window_id": 132144 }),
        true,
    )
    .await
    .unwrap();
    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "batch_actions",
        json!({
            "pid": 7700,
            "window_id": 132144,
            "delay_ms": 0,
            "steps": [
                { "tool": "click", "args": { "element_token": "s00000001:99" } },
                { "tool": "scroll", "args": { "direction": "down" } },
                { "tool": "press_key", "args": { "key": "Enter" } }
            ]
        }),
        true,
    )
    .await
    .unwrap();
    assert_eq!(res["isError"], true, "{res}");
    assert_eq!(res["structuredContent"]["executed"], 1);
    assert_eq!(res["structuredContent"]["planned"], 3);
    assert_eq!(
        res["structuredContent"]["partial"], true,
        "the stopped batch must say it is partial: {res}"
    );
    assert_eq!(res["structuredContent"]["aborted_at_step"], 2);
    assert_eq!(
        res["structuredContent"]["abort_reason"], "target_window_closed",
        "{res}"
    );
    assert_eq!(
        res["structuredContent"]["results"]
            .as_array()
            .map(|rows| rows.len()),
        Some(2),
        "the executed step plus the step that was not fired: {res}"
    );
    // The remaining steps never reached the driver.
    let calls = driver.calls();
    let action_tools: Vec<&str> = calls
        .iter()
        .map(|(name, _)| name.as_str())
        .filter(|name| !matches!(*name, "get_window_state" | "list_windows"))
        .collect();
    assert_eq!(
        action_tools,
        vec!["click"],
        "the batch must stop instead of firing on a stale picture: {calls:?}"
    );
    // The probe is the cheap unit, never a second tree walk.
    let cost = state.last_read_cost();
    assert_eq!(cost.light_polls, 2, "one enumeration per step: {cost:?}");
    assert_eq!(
        cost.full_tree_reads, 1,
        "the only tree walk is the batch's own observe read: {cost:?}"
    );
}

/// (B1) An unverifiable OS window handle must never cut the batch: the
/// visibility probe reports `valid: false` both on the non-Windows stub and
/// for a handle it cannot resolve, and that means "could not verify", not
/// "closed". The enumerations keep answering, both steps fire.
#[tokio::test]
async fn batch_survives_an_unverifiable_os_window_probe() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    // Take the native path: with the mock default the OS leg is skipped and
    // the stub/unknown-handle branch would never be exercised.
    state.disable_live_win_focus = false;
    let mut driver = MockDriver::with_responses(vec![
        Ok(edge_window_state_payload(1797123428894416, "s00000001")),
        Ok(window_list_payload(vec![window_entry(7700, 132144, "Edge")])),
        Ok(json!({ "content": [{ "type": "text", "text": "scrolled" }], "isError": false })),
        Ok(window_list_payload(vec![window_entry(7700, 132144, "Edge")])),
        Ok(json!({ "content": [{ "type": "text", "text": "scrolled" }], "isError": false })),
        Ok(edge_window_state_payload(1797123428895555, "s00000002")),
    ]);
    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 7700, "window_id": 132144 }),
        true,
    )
    .await
    .unwrap();
    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "batch_actions",
        json!({
            "pid": 7700,
            "window_id": 132144,
            "delay_ms": 0,
            "steps": [
                { "tool": "scroll", "args": { "direction": "down" } },
                { "tool": "scroll", "args": { "direction": "down" } }
            ]
        }),
        true,
    )
    .await
    .unwrap();
    assert_eq!(res["isError"], false, "{res}");
    assert_eq!(
        res["structuredContent"]["executed"], 2,
        "an unverifiable handle may not stop the batch: {res}"
    );
    assert!(
        res["structuredContent"].get("aborted_at_step").is_none(),
        "{res}"
    );
    // Both probes really ran: the OS leg did not pre-empt the enumeration.
    assert_eq!(
        state.last_read_cost().light_polls, 2,
        "the enumeration leg stayed live: {:?}",
        state.last_read_cost()
    );
}

/// (M2) The sibling light probe treats an unreadable enumeration as
/// "unavailable", never as a closed window. The same payload shapes (and a
/// failed / errored probe) must let the batch continue instead of aborting on
/// evidence it does not have.
#[tokio::test]
async fn batch_predicate_abstains_on_an_unreadable_window_list() {
    for (label, probe) in [
        ("empty list", Ok(window_list_payload(vec![]))),
        (
            "entries without an id",
            Ok(window_list_payload(vec![json!({
                "pid": 7700,
                "title": "Edge",
                "class_name": "Chrome_WidgetWin_1",
            })])),
        ),
        (
            "no window list at all",
            Ok(json!({ "content": [{ "type": "text", "text": "windows" }], "isError": false })),
        ),
        (
            "the probe call failed",
            Err("list_windows timed out".to_string()),
        ),
        (
            "the probe answered with an error",
            Ok(json!({
                "content": [{ "type": "text", "text": "window_minimized" }],
                "isError": true
            })),
        ),
    ] {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = MockDriver::with_responses(vec![
            Ok(edge_window_state_payload(1797123428894416, "s00000001")),
            // The probe abstains here, so this list is never read as "closed".
            probe,
            Ok(json!({ "content": [{ "type": "text", "text": "clicked" }], "isError": false })),
            Ok(json!({ "content": [{ "type": "text", "text": "scrolled" }], "isError": false })),
            Ok(edge_window_state_payload(1797123428895555, "s00000002")),
        ]);
        let _ = execute_computer_tool(
            &mut state,
            &mut driver,
            "get_window_state",
            json!({ "pid": 7700, "window_id": 132144 }),
            true,
        )
        .await
        .unwrap();
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "batch_actions",
            json!({
                "pid": 7700,
                "window_id": 132144,
                "delay_ms": 0,
                "steps": [
                    { "tool": "click", "args": { "element_token": "s00000001:99" } },
                    { "tool": "scroll", "args": { "direction": "down" } }
                ]
            }),
            true,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], false, "{label}: {res}");
        assert_eq!(
            res["structuredContent"]["executed"], 2,
            "{label}: an unreadable list is evidence of nothing: {res}"
        );
        assert!(
            res["structuredContent"].get("abort_reason").is_none(),
            "{label}: {res}"
        );
        // One abstaining probe, then the enumeration leg is retired (no
        // per-step enumeration is paid for an answer that never comes).
        assert_eq!(
            state.last_read_cost().light_polls,
            1,
            "{label}: {:?}",
            state.last_read_cost()
        );
    }
}

/// (M3) The title baseline is refreshed by every observation, and the first
/// step is probed too — so a title move caused by step 1 is caught before
/// step 2 fires instead of being absorbed as "calibration".
#[tokio::test]
async fn batch_predicate_catches_a_title_move_caused_by_the_first_step() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![
        Ok(edge_window_state_payload(1797123428894416, "s00000001")),
        Ok(window_list_payload(vec![window_entry(7700, 132144, "Edge")])),
        Ok(json!({ "content": [{ "type": "text", "text": "clicked" }], "isError": false })),
        // Step 1 navigated: the OS window title moved with it.
        Ok(window_list_payload(vec![window_entry(
            7700,
            132144,
            "Edge — Checkout",
        )])),
        Ok(edge_window_state_payload(1797123428895555, "s00000002")),
    ]);
    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 7700, "window_id": 132144 }),
        true,
    )
    .await
    .unwrap();
    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "batch_actions",
        json!({
            "pid": 7700,
            "window_id": 132144,
            "delay_ms": 0,
            "steps": [
                { "tool": "click", "args": { "element_token": "s00000001:99" } },
                { "tool": "scroll", "args": { "direction": "down" } }
            ]
        }),
        true,
    )
    .await
    .unwrap();
    assert_eq!(res["isError"], true, "{res}");
    assert_eq!(
        res["structuredContent"]["executed"], 1,
        "step 2 must not fire on the old screen: {res}"
    );
    assert_eq!(res["structuredContent"]["aborted_at_step"], 2);
    assert_eq!(
        res["structuredContent"]["abort_reason"], "context_title_changed",
        "{res}"
    );
    assert_eq!(res["structuredContent"]["partial"], true);
}

/// (M4) The probe judges the window the *next step's own token* belongs to.
/// A token from window B must not be vouched for by window A's entry (the
/// fail-open the predicate exists to prevent), and the reverse direction must
/// not abort either: window B being present while A is gone is a valid batch.
#[tokio::test]
async fn batch_predicate_judges_the_token_owner_window() {
    // Window A is the read window; window B owns the second step's token.
    let mut win_b = edge_window_state_payload(1797123428890001, "sB");
    win_b["structuredContent"]["pid"] = json!(8800);
    win_b["structuredContent"]["window_id"] = json!(999);

    for (label, second_probe, expect_abort) in [
        (
            "B is gone while A is still there",
            window_list_payload(vec![window_entry(7700, 132144, "Edge")]),
            true,
        ),
        (
            "B is there while A is gone",
            window_list_payload(vec![window_entry(8800, 999, "Edge B")]),
            false,
        ),
    ] {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = MockDriver::with_responses(vec![
            Ok(edge_window_state_payload(1797123428894416, "sA")),
            Ok(win_b.clone()),
            Ok(window_list_payload(vec![window_entry(7700, 132144, "Edge")])),
            Ok(json!({ "content": [{ "type": "text", "text": "clicked" }], "isError": false })),
            Ok(second_probe),
            Ok(json!({ "content": [{ "type": "text", "text": "clicked" }], "isError": false })),
            Ok(edge_window_state_payload(1797123428895555, "s2")),
            Ok(edge_window_state_payload(1797123428895555, "s2")),
        ]);
        let _ = execute_computer_tool(
            &mut state,
            &mut driver,
            "get_window_state",
            json!({ "pid": 7700, "window_id": 132144 }),
            true,
        )
        .await
        .unwrap();
        let _ = execute_computer_tool(
            &mut state,
            &mut driver,
            "get_window_state",
            json!({ "pid": 8800, "window_id": 999 }),
            true,
        )
        .await
        .unwrap();
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "batch_actions",
            json!({
                "pid": 7700,
                "window_id": 132144,
                "delay_ms": 0,
                "steps": [
                    { "tool": "click", "args": { "element_token": "sA:99" } },
                    { "tool": "click", "args": { "element_token": "sB:99" } }
                ]
            }),
            true,
        )
        .await
        .unwrap();
        if expect_abort {
            assert_eq!(res["isError"], true, "{label}: {res}");
            assert_eq!(
                res["structuredContent"]["executed"], 1,
                "{label}: the second window's token must not be vouched for by the first: {res}"
            );
            assert_eq!(res["structuredContent"]["aborted_at_step"], 2, "{label}");
            assert_eq!(
                res["structuredContent"]["abort_reason"], "target_window_closed",
                "{label}: {res}"
            );
        } else {
            assert_eq!(res["isError"], false, "{label}: {res}");
            assert_eq!(
                res["structuredContent"]["executed"], 2,
                "{label}: a present target window is not a mismatch: {res}"
            );
            assert!(res["structuredContent"].get("abort_reason").is_none(), "{label}");
        }
    }
}

/// (M5) A step a guard refused never became an action: it is counted as
/// `rejected`, never as `executed`, and a batch that fired nothing pays no
/// tree walk even though `observe_after` defaults to true. `partial` follows
/// the fired count.
#[tokio::test]
async fn batch_rejected_steps_are_not_executed_and_cost_no_walk() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![
        Ok(edge_window_state_payload(1797123428894416, "s00000001")),
    ]);
    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 7700, "window_id": 132144 }),
        true,
    )
    .await
    .unwrap();
    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "batch_actions",
        json!({
            "pid": 7700,
            "window_id": 132144,
            "delay_ms": 0,
            "stop_on_error": false,
            // Coordinate-targeted form writes are refused before firing;
            // `repeat: 2` proves the expanded count, not the byte count.
            "steps": [
                { "tool": "type_text", "args": { "x": 400, "y": 300, "text": "a" }, "repeat": 2 },
                { "tool": "type_text", "args": { "x": 400, "y": 300, "text": "b" } }
            ]
        }),
        true,
    )
    .await
    .unwrap();
    assert_eq!(res["structuredContent"]["executed"], 0, "{res}");
    assert_eq!(
        res["structuredContent"]["rejected"], 3,
        "three expanded actions, none of them fired: {res}"
    );
    assert_eq!(res["structuredContent"]["planned"], 3);
    assert_eq!(res["structuredContent"]["partial"], true, "{res}");
    assert_eq!(
        state.last_read_cost().full_tree_reads, 0,
        "nothing fired, so there is nothing to observe: {:?}",
        state.last_read_cost()
    );
    assert_eq!(
        driver.calls().len(),
        1,
        "only the seed read: no action, no probe, no observe walk"
    );
}

/// (M7/M6) A predicate mismatch stops the batch even with
/// `stop_on_error: false`: the remaining steps were planned against a picture
/// that no longer holds, and firing them anyway is the failure mode.
#[tokio::test]
async fn batch_predicate_stops_even_without_stop_on_error() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![
        Ok(edge_window_state_payload(1797123428894416, "s00000001")),
        Ok(window_list_payload(vec![window_entry(7700, 132144, "Edge")])),
        Ok(json!({ "content": [{ "type": "text", "text": "scrolled" }], "isError": false })),
        Ok(window_list_payload(vec![window_entry(8800, 999, "Other")])),
        Ok(edge_window_state_payload(1797123428895555, "s00000002")),
    ]);
    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 7700, "window_id": 132144 }),
        true,
    )
    .await
    .unwrap();
    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "batch_actions",
        json!({
            "pid": 7700,
            "window_id": 132144,
            "delay_ms": 0,
            "stop_on_error": false,
            "steps": [
                { "tool": "scroll", "args": { "direction": "down" } },
                { "tool": "scroll", "args": { "direction": "down" } },
                { "tool": "scroll", "args": { "direction": "down" } }
            ]
        }),
        true,
    )
    .await
    .unwrap();
    assert_eq!(res["isError"], true, "{res}");
    assert_eq!(
        res["structuredContent"]["executed"], 1,
        "the third step must not run either: {res}"
    );
    assert_eq!(res["structuredContent"]["planned"], 3);
    assert_eq!(res["structuredContent"]["aborted_at_step"], 2);
    assert_eq!(
        res["structuredContent"]["abort_reason"], "target_window_closed",
        "{res}"
    );
    assert_eq!(res["structuredContent"]["partial"], true);
}

/// Every step keeps its own guards, even the steps that follow an executed
/// one: the between-step predicate is *added* to the per-step takeover and
/// sensitive-form checks, never a replacement for them.
#[tokio::test]
async fn batch_later_steps_still_run_their_own_form_guard() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![
        Ok(edge_window_state_payload(1797123428894416, "s00000001")),
        Ok(window_list_payload(vec![window_entry(7700, 132144, "Edge")])),
        Ok(json!({ "content": [{ "type": "text", "text": "clicked" }], "isError": false })),
        // The predicate passes again, so the batch reaches step 2 — where the
        // sensitive-form guard must decide.
        Ok(window_list_payload(vec![window_entry(7700, 132144, "Edge")])),
        Ok(edge_window_state_payload(1797123428895555, "s00000002")),
    ]);
    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 7700, "window_id": 132144 }),
        true,
    )
    .await
    .unwrap();
    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "batch_actions",
        json!({
            "pid": 7700,
            "window_id": 132144,
            "delay_ms": 0,
            "steps": [
                { "tool": "click", "args": { "element_token": "s00000001:99" } },
                { "tool": "type_text", "args": { "element_token": "s00000001:101", "text": "gizli" } }
            ]
        }),
        true,
    )
    .await
    .unwrap();
    assert_eq!(res["isError"], true, "{res}");
    assert_eq!(res["structuredContent"]["executed"], 1);
    assert_eq!(
        res["structuredContent"]["rejected"], 1,
        "the refused write is reported apart from the fired click: {res}"
    );
    assert_eq!(res["structuredContent"]["results"][0]["ok"], true);
    assert_eq!(
        res["structuredContent"]["results"][1]["ok"], false,
        "step 2 is refused, not skipped silently: {res}"
    );
    assert!(
        res["structuredContent"]["results"][1]["error"]
            .as_str()
            .unwrap_or_default()
            .contains("sensitive/password"),
        "the form guard verdict must be the step's own: {res}"
    );
    // The refused write never reached the driver.
    assert!(
        driver
            .calls()
            .iter()
            .all(|(name, _)| name != "type_text"),
        "a refused step must not be forwarded: {:?}",
        driver.calls()
    );
}

/// `observe_screenshot: true` still asks for a frame, pre-downscaled to the
/// 1280x720 class; the batch's own bounds win over that default.
#[tokio::test]
async fn batch_observe_screenshot_is_pre_downscaled() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![
        Ok(edge_window_state_payload(1797123428894416, "s00000001")),
        Ok(json!({ "content": [{ "type": "text", "text": "clicked" }], "isError": false })),
        Ok(edge_window_state_payload(1797123428895555, "s00000002")),
    ]);
    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 7700, "window_id": 132144 }),
        true,
    )
    .await
    .unwrap();
    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "batch_actions",
        json!({
            "pid": 7700,
            "window_id": 132144,
            "delay_ms": 0,
            "observe_after": true,
            "observe_screenshot": true,
            "steps": [{ "tool": "click", "args": { "element_token": "s00000001:99" } }]
        }),
        true,
    )
    .await
    .unwrap();
    assert_eq!(res["isError"], false);
    let calls = driver.calls();
    let observe = &calls[2].1;
    assert_eq!(observe["include_screenshot"], true);
    assert_eq!(
        observe["max_image_dimension"], 1280,
        "the 1280x720 class is the re-read default: {observe}"
    );
    assert!(
        observe.get("max_width").is_none() && observe.get("max_height").is_none(),
        "KumoBot keys never reach the driver: {observe}"
    );
    // The default box is the 1280x720 class (checked on the observe args
    // builder itself, so the batch input and the forwarded read can never
    // drift apart).
    let default_observe = super::actions::observe_read_args(
        &json!({ "observe_screenshot": true }),
        7700,
        132144,
    );
    assert_eq!(default_observe["max_width"], SCREENSHOT_WIDTH);
    assert_eq!(default_observe["max_height"], SCREENSHOT_HEIGHT);

    // The batch's own bound wins over the default box.
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![
        Ok(edge_window_state_payload(1797123428894416, "s00000003")),
        Ok(json!({ "content": [{ "type": "text", "text": "clicked" }], "isError": false })),
        Ok(edge_window_state_payload(1797123428895555, "s00000004")),
    ]);
    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 7700, "window_id": 132144 }),
        true,
    )
    .await
    .unwrap();
    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "batch_actions",
        json!({
            "pid": 7700,
            "window_id": 132144,
            "delay_ms": 0,
            "observe_after": true,
            "observe_screenshot": true,
            "observe_max_width": 800,
            "observe_max_height": 600,
            "steps": [{ "tool": "click", "args": { "element_token": "s00000003:99" } }]
        }),
        true,
    )
    .await
    .unwrap();
    let calls = driver.calls();
    assert_eq!(
        calls[2].1["max_image_dimension"], 800,
        "the batch's own box long edge wins: {:?}",
        calls[2].1
    );
}

/// The KumoBot pre-downscale box (`max_width`/`max_height`) collapses into
/// the driver's single long-edge bound, the KumoBot keys never reach the
/// driver, a caller-supplied driver bound is never overwritten, and an
/// out-of-range box is clamped instead of trusted.
#[tokio::test]
async fn get_window_state_translates_pre_downscale_box_to_long_edge_bound() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![
        Ok(edge_window_state_payload(1797123428894416, "s1")),
        Ok(edge_window_state_payload(1797123428894416, "s2")),
        Ok(edge_window_state_payload(1797123428894416, "s3")),
    ]);
    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({
            "pid": 7700, "window_id": 132144, "include_screenshot": true,
            "max_width": 1280, "max_height": 720
        }),
        true,
    )
    .await
    .unwrap();
    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({
            "pid": 7700, "window_id": 132144, "include_screenshot": true,
            "max_width": 900, "max_height": 600, "max_image_dimension": 400
        }),
        true,
    )
    .await
    .unwrap();
    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 7700, "window_id": 132144, "max_width": 99999 }),
        true,
    )
    .await
    .unwrap();
    let calls = driver.calls();
    assert_eq!(
        calls[0].1["max_image_dimension"], 1280,
        "1280x720 collapses to the 1280 long edge: {:?}",
        calls[0].1
    );
    assert!(
        calls[0].1.get("max_width").is_none() && calls[0].1.get("max_height").is_none(),
        "KumoBot keys are stripped before forwarding: {:?}",
        calls[0].1
    );
    assert_eq!(
        calls[1].1["max_image_dimension"], 400,
        "the driver's own bound is never overwritten: {:?}",
        calls[1].1
    );
    assert_eq!(
        calls[2].1["max_image_dimension"], MAX_SCREENSHOT_LONG_EDGE,
        "an absurd box is clamped: {:?}",
        calls[2].1
    );
}

#[test]
fn augment_tools_list_adds_the_four_semantic_tools_and_new_parameters() {
    let mut resp = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "result": {
            "tools": [
                {
                    "name": "get_window_state",
                    "description": "Walk tree",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "pid": { "type": "integer" }
                        }
                    }
                },
                {
                    "name": "scroll",
                    "description": "Scroll",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "direction": { "type": "string" },
                            "ui_tree_revision": { "type": "integer" }
                        }
                    }
                }
            ]
        }
    });
    augment_tools_list_response(&mut resp, "computer-ccddeeff");
    let tools = resp["result"]["tools"].as_array().unwrap();
    // 2 driver tools (still advertised on the wire) + the 4 semantic tools.
    assert_eq!(tools.len(), 6);
    for semantic in kumo_proto::COMPUTER_SEMANTIC_TOOLS {
        assert!(
            tools.iter().any(|t| t["name"] == *semantic),
            "{semantic} missing"
        );
    }
    for retired in [
        "batch_actions",
        "wait_for_change",
        "scroll_into_view",
        "wait_for_window",
        "list_screens",
    ] {
        assert!(
            !tools.iter().any(|t| t["name"] == retired),
            "{retired} must not be advertised anymore"
        );
    }
    let gws = tools
        .iter()
        .find(|t| t["name"] == "get_window_state")
        .unwrap();
    assert!(gws["inputSchema"]["properties"]["content_only"].is_object());
    assert!(gws["inputSchema"]["properties"]["exclude_offscreen"].is_object());
    let scr = tools.iter().find(|t| t["name"] == "scroll").unwrap();
    assert!(scr["inputSchema"]["properties"]["repeat"].is_object());
    assert!(scr["inputSchema"]["properties"]["foreground_fallback"].is_object());
    assert!(scr["inputSchema"]["properties"]["ui_tree_revision"]["anyOf"].is_array());
}

#[test]
fn desktop_transform_injects_valid_capture_and_drops_menu_expand_only() {
    // Direct transform test: a valid capture id reaches the header and
    // the fake menu `expand` is dropped; structured stays untouched.
    let md = "snapshot_id=d1 elements=1\n- [0] MenuItem \"File\" actions=[expand, invoke]";
    let mut result = json!({
        "content": [{ "type": "text", "text": md }],
        "structuredContent": {
            "snapshot_id": "d1",
            "capture_id": "capture_ab12cd34_0000000000000001",
            "elements": [{ "element_index": 0, "role": "MenuItem", "label": "File" }]
        },
        "isError": false
    });
    apply_desktop_text_transforms(&mut result);
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("snapshot_id=d1 capture_id=capture_ab12cd34_0000000000000001"),
        "{text}"
    );
    let menu_line = text.lines().find(|l| l.contains("[0]")).unwrap();
    assert!(menu_line.contains("actions=[invoke]"), "{menu_line}");
    assert_eq!(
        result["structuredContent"]["capture_id"],
        "capture_ab12cd34_0000000000000001"
    );

    // Hostile id (newline forge attempt): never injected, structured
    // passed through byte-for-byte, menu filtering still applies.
    let hostile = "cap-1\nsnapshot_id=evil";
    let mut result = json!({
        "content": [{ "type": "text", "text": md }],
        "structuredContent": {
            "snapshot_id": "d1",
            "capture_id": hostile,
            "elements": [{ "element_index": 0, "role": "MenuItem", "label": "File" }]
        },
        "isError": false
    });
    apply_desktop_text_transforms(&mut result);
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(!text.contains("capture_id="), "{text}");
    assert!(!text.contains("snapshot_id=evil"), "{text}");
    assert_eq!(result["structuredContent"]["capture_id"], hostile);
    let menu_line = text.lines().find(|l| l.contains("[0]")).unwrap();
    assert!(menu_line.contains("actions=[invoke]"), "{menu_line}");
}

#[test]
fn win_focus_occlusion_skip_and_warning_formatting() {
    use win_focus::{
        compute_occlusion, format_visibility_warning, should_skip_z_order_window, ScreenRect,
        WindowVisibilityInfo, WS_EX_TOOLWINDOW,
    };

    let normal = ScreenRect {
        left: 0,
        top: 0,
        right: 800,
        bottom: 600,
    };
    assert!(should_skip_z_order_window(
        "KumoComputerOverlayPill",
        0,
        true,
        false,
        false,
        normal
    ));
    assert!(should_skip_z_order_window(
        "Chrome_WidgetWin_1",
        WS_EX_TOOLWINDOW,
        true,
        false,
        false,
        normal
    ));
    assert!(should_skip_z_order_window(
        "Chrome_WidgetWin_1",
        0,
        true,
        false,
        true,
        normal
    ));
    assert!(!should_skip_z_order_window(
        "Chrome_WidgetWin_1",
        0,
        true,
        false,
        false,
        normal
    ));

    let target = ScreenRect {
        left: 100,
        top: 100,
        right: 900,
        bottom: 700,
    };
    // Small corner overlap (<25%, misses center) -> not occluded
    let corner = ScreenRect {
        left: 100,
        top: 100,
        right: 250,
        bottom: 250,
    };
    let (occ, pct) = compute_occlusion(target, &[("Corner".into(), corner)]);
    assert_eq!(occ, None);
    assert!(pct < 25);

    // Covering center even with <25% area -> occluded
    let modal = ScreenRect {
        left: 450,
        top: 350,
        right: 550,
        bottom: 450,
    };
    let (occ, _) = compute_occlusion(target, &[("Modal".into(), modal)]);
    assert_eq!(occ.as_deref(), Some("Modal"));

    // Large covering window (>=25%)
    let cover = ScreenRect {
        left: 100,
        top: 100,
        right: 600,
        bottom: 700,
    };
    let (occ, pct) = compute_occlusion(target, &[("KumoBot".into(), cover)]);
    assert_eq!(occ.as_deref(), Some("KumoBot"));
    assert!(pct >= 25);

    let info = WindowVisibilityInfo {
        valid: true,
        is_visible: true,
        is_foreground: false,
        is_minimized: false,
        is_cloaked: false,
        actual_fg_hwnd: Some(42),
        actual_fg_title: Some("KumoBot".into()),
        occluded_by: Some("KumoBot".into()),
        overlap_ratio_pct: 62,
    };
    let banner = format_visibility_warning(&info).expect("banner expected");
    assert!(banner.contains("covered_by=\"KumoBot\""), "{banner}");
    assert!(banner.contains("foreground=\"KumoBot\""), "{banner}");
    assert!(banner.contains("overlap=62%"), "{banner}");
}

#[test]
fn win_focus_multi_window_cumulative_occlusion() {
    use win_focus::{compute_occlusion, ScreenRect};

    let target = ScreenRect {
        left: 0,
        top: 0,
        right: 100,
        bottom: 100,
    };

    // Two disjoint 15% corners (neither >= 25%, neither covers center 50,50)
    // accumulate to 30% >= 25% -> occluded.
    let w1 = ScreenRect {
        left: 0,
        top: 0,
        right: 30,
        bottom: 50,
    };
    let w2 = ScreenRect {
        left: 70,
        top: 50,
        right: 100,
        bottom: 100,
    };
    let (occ, pct) = compute_occlusion(target, &[("Win1".into(), w1), ("Win2".into(), w2)]);
    assert_eq!(occ.as_deref(), Some("Win1"));
    assert_eq!(pct, 30);

    // Two overlapping 40% strips sharing 20% overlap -> union is 60%, not 80%.
    let o1 = ScreenRect {
        left: 0,
        top: 0,
        right: 40,
        bottom: 100,
    };
    let o2 = ScreenRect {
        left: 20,
        top: 0,
        right: 60,
        bottom: 100,
    };
    let (occ, pct) = compute_occlusion(target, &[("Strip1".into(), o1), ("Strip2".into(), o2)]);
    assert_eq!(occ.as_deref(), Some("Strip1"));
    assert_eq!(pct, 60);

    // Two small disjoint 10% windows -> 20% < 25%, misses center -> not occluded.
    let s1 = ScreenRect {
        left: 0,
        top: 0,
        right: 20,
        bottom: 50,
    };
    let s2 = ScreenRect {
        left: 80,
        top: 50,
        right: 100,
        bottom: 100,
    };
    let (occ, pct) = compute_occlusion(target, &[("Small1".into(), s1), ("Small2".into(), s2)]);
    assert_eq!(occ, None);
    assert_eq!(pct, 20);
}

#[tokio::test]
async fn collision_hint_uses_wb_y_plus_h_across_monitors() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    // Window placed on upper monitor at y = -800, h = 600 (bottom = -200).
    let mut upper_payload = edge_window_state_payload(1797123428894416, "s_upper");
    upper_payload["structuredContent"]["window_bounds"] =
        json!({ "x": 0, "y": -800, "w": 1200, "h": 600 });

    let mut driver = MockDriver::with_responses(vec![
        Ok(upper_payload),
        Ok(json!({
            "content": [{ "type": "text", "text": "foreground_unavailable" }],
            "isError": true
        })),
        Ok(json!({ "content": [{ "type": "text", "text": "brought" }], "isError": false })),
        Ok(json!({
            "content": [{ "type": "text", "text": "foreground_unavailable" }],
            "isError": true
        })),
    ]);

    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 7700, "window_id": 132144 }),
        true,
    )
    .await
    .unwrap();

    // Click near bottom edge of upper monitor window (y = -250 >= -800 + 600 - 120 = -320)
    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "click",
        json!({ "pid": 7700, "window_id": 132144, "x": 400, "y": -250, "delivery_mode": "foreground" }),
        true,
    )
    .await
    .unwrap();
    let txt = res["content"][0]["text"].as_str().unwrap();
    assert!(
        txt.contains("bottom edge"),
        "expected bottom-edge hint at y=-250 on [-800..-200]: {txt}"
    );
}

#[tokio::test]
async fn per_window_snapshot_retention_prevents_cross_window_eviction() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    // Seed Window B (pid=8800, wid=999)
    let mut win_b = edge_window_state_payload(1797123428890001, "snapB");
    win_b["structuredContent"]["pid"] = json!(8800);
    win_b["structuredContent"]["window_id"] = json!(999);
    win_b["structuredContent"]["elements"][4]["element_token"] = json!("snapB:99");

    let mut responses = vec![Ok(win_b)];
    for i in 0..20 {
        responses.push(Ok(edge_window_state_payload(
            1797123428891000 + i,
            &format!("snapA_{i}"),
        )));
    }
    let mut driver = MockDriver::with_responses(responses);

    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 8800, "window_id": 999 }),
        false,
    )
    .await
    .unwrap();

    for _ in 0..20 {
        let _ = execute_computer_tool(
            &mut state,
            &mut driver,
            "get_window_state",
            json!({ "pid": 7700, "window_id": 132144 }),
            false,
        )
        .await
        .unwrap();
    }

    assert!(
        state.element_for_token("snapB:99").is_some(),
        "polling Window A 20 times must not evict Window B's snapshot"
    );
}

#[test]
fn capture_id_header_injection_ignores_capture_id_in_body() {
    let md = "window_id=1 pid=2 snapshot_id=s1 ui_tree_revision=1\n\n\
        - [0] StaticText \"element label mentions capture_id=fake_in_body\"";
    let out = inject_capture_id_into_header(md, "cap_real_123");
    assert!(
        out.starts_with("window_id=1 pid=2 snapshot_id=s1 capture_id=cap_real_123 "),
        "{out}"
    );
}

#[tokio::test]
async fn foreground_recovery_runs_for_hotkey_and_skips_unrelated_window_on_desktop_click() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![
        Ok(edge_window_state_payload(1797123428894416, "s00000001")),
        Ok(
            json!({ "content": [{ "type": "text", "text": "foreground_unavailable" }], "isError": true }),
        ),
        Ok(json!({ "content": [{ "type": "text", "text": "brought" }], "isError": false })),
        Ok(json!({ "content": [{ "type": "text", "text": "hotkey ok" }], "isError": false })),
        Ok(
            json!({ "content": [{ "type": "text", "text": "foreground_unavailable" }], "isError": true }),
        ),
    ]);

    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 7700, "window_id": 132144 }),
        true,
    )
    .await
    .unwrap();

    // Explicit window hotkey WITHOUT delivery_mode="foreground" still recovers!
    let hotkey_res = execute_computer_tool(
        &mut state,
        &mut driver,
        "hotkey",
        json!({ "pid": 7700, "window_id": 132144, "keys": ["ctrl", "l"] }),
        true,
    )
    .await
    .unwrap();
    assert_eq!(hotkey_res["isError"], false);

    // Coordinate click WITHOUT pid/window_id must NOT bring_to_front the old Edge window.
    let desktop_click = execute_computer_tool(
        &mut state,
        &mut driver,
        "click",
        json!({ "x": 20, "y": 30, "delivery_mode": "foreground" }),
        true,
    )
    .await
    .unwrap();
    assert_eq!(desktop_click["isError"], true);
    let calls = driver.calls();
    assert_eq!(
        calls.len(),
        5,
        "no bogus bring_to_front on desktop click: {calls:?}"
    );
    assert_eq!(calls[2].0, "bring_to_front");
}

#[tokio::test]
async fn launch_app_triggers_bring_to_front_when_window_id_present() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![
        Ok(json!({
            "content": [{ "type": "text", "text": "launched" }],
            "structuredContent": { "pid": 4444, "window_id": 555555 },
            "isError": false
        })),
        Ok(json!({
            "content": [{ "type": "text", "text": "brought" }],
            "isError": false
        })),
    ]);

    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "launch_app",
        json!({ "app": "notepad.exe" }),
        true,
    )
    .await
    .unwrap();
    assert_eq!(res["isError"], false);
    let calls = driver.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "launch_app");
    assert_eq!(calls[1].0, "bring_to_front");
    assert_eq!(calls[1].1["pid"], 4444);
    assert_eq!(calls[1].1["window_id"], 555555);
}

/// A standalone mutation the window refused in background UIA mode is
/// re-sent ONCE with `delivery_mode: "foreground"` inside the same tool
/// call, so the agent does not need a manual retry turn.
#[tokio::test]
async fn type_text_with_background_unavailable_auto_escalates_to_foreground() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![
        Ok(edge_window_state_payload(1797123428894416, "s00000001")),
        Ok(json!({
            "content": [{ "type": "text", "text": "background_unavailable: Chrome_WidgetWin_1 accepts no background UIA input" }],
            "structuredContent": { "error_code": "background_unavailable" },
            "isError": true
        })),
        Ok(json!({
            "content": [{ "type": "text", "text": "typed into foreground window" }],
            "isError": false
        })),
    ]);

    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 7700, "window_id": 132144 }),
        true,
    )
    .await
    .unwrap();

    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "type_text",
        json!({
            "pid": 7700,
            "window_id": 132144,
            "element_token": "s00000001:99",
            "text": "hello"
        }),
        true,
    )
    .await
    .unwrap();

    assert_eq!(res["isError"], false);
    assert_eq!(res["structuredContent"]["delivery_mode_used"], "foreground");
    assert_eq!(res["structuredContent"]["background_fallback"], true);
    assert!(
        res["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("delivery_mode=\"foreground\""),
        "text must state the retry honestly: {}",
        res["content"][0]["text"]
    );

    let calls = driver.calls();
    let type_calls: Vec<&(String, Value)> = calls
        .iter()
        .filter(|(tool, _)| tool.as_str() == "type_text")
        .collect();
    assert_eq!(
        type_calls.len(),
        2,
        "exactly one foreground retry: {calls:?}"
    );
    assert!(
        type_calls[0].1.get("delivery_mode").is_none(),
        "first attempt must stay in the caller's default background mode"
    );
    assert_eq!(type_calls[1].1["delivery_mode"], "foreground");
    assert_eq!(type_calls[1].1["element_token"], "s00000001:99");
    assert_eq!(type_calls[1].1["text"], "hello");
    assert_eq!(type_calls[1].1["pid"], 7700);
    assert_eq!(type_calls[1].1["window_id"], 132144);
}

/// If the foreground retry fails too, the honest failure is returned —
/// only `delivery_mode_used` records the attempt, nothing claims success.
#[tokio::test]
async fn failed_foreground_escalation_reports_attempt_without_inventing_success() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let bg_err = json!({
        "content": [{ "type": "text", "text": "background_unavailable: refused" }],
        "structuredContent": { "error_code": "background_unavailable" },
        "isError": true
    });
    let mut driver = MockDriver::with_responses(vec![
        Ok(edge_window_state_payload(1797123428894416, "s00000001")),
        Ok(bg_err.clone()),
        Ok(bg_err),
    ]);

    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 7700, "window_id": 132144 }),
        true,
    )
    .await
    .unwrap();

    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "type_text",
        json!({
            "pid": 7700,
            "window_id": 132144,
            "element_token": "s00000001:99",
            "text": "hello"
        }),
        true,
    )
    .await
    .unwrap();

    assert_eq!(res["isError"], true);
    assert_eq!(res["structuredContent"]["delivery_mode_used"], "foreground");
    assert!(res["structuredContent"]
        .get("background_fallback")
        .is_none());
    let txt = res["content"][0]["text"].as_str().unwrap();
    assert!(
        !txt.contains("retried with"),
        "a failed retry must not claim a foreground success: {txt}"
    );

    let calls = driver.calls();
    let type_calls = calls
        .iter()
        .filter(|(tool, _)| tool.as_str() == "type_text")
        .count();
    assert_eq!(type_calls, 2, "still only one retry: {calls:?}");
    assert_eq!(calls[2].1["delivery_mode"], "foreground");
}

/// The caller asked for a delivery mode itself, so the middleware must
/// not re-route the call: the failure stays a single driver call.
#[tokio::test]
async fn explicit_foreground_delivery_is_not_retried() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![
        Ok(edge_window_state_payload(1797123428894416, "s00000001")),
        Ok(json!({
            "content": [{ "type": "text", "text": "background_unavailable: refused" }],
            "structuredContent": { "error_code": "background_unavailable" },
            "isError": true
        })),
    ]);

    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 7700, "window_id": 132144 }),
        true,
    )
    .await
    .unwrap();

    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "type_text",
        json!({
            "pid": 7700,
            "window_id": 132144,
            "element_token": "s00000001:99",
            "text": "hello",
            "delivery_mode": "foreground"
        }),
        true,
    )
    .await
    .unwrap();

    assert_eq!(res["isError"], true);
    let calls = driver.calls();
    assert_eq!(calls.len(), 2, "read + one type_text, no retry: {calls:?}");
    assert_eq!(calls[1].0, "type_text");
    assert_eq!(calls[1].1["delivery_mode"], "foreground");
    assert!(res["structuredContent"].get("delivery_mode_used").is_none());
}

/// Reads are never escalated: repeating them would not deliver input.
#[tokio::test]
async fn read_tools_are_never_escalated_on_background_unavailable() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![Ok(json!({
        "content": [{ "type": "text", "text": "background_unavailable: no UIA yet" }],
        "structuredContent": { "error_code": "background_unavailable" },
        "isError": true
    }))]);

    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 7700, "window_id": 132144 }),
        true,
    )
    .await
    .unwrap();

    assert_eq!(res["isError"], true);
    let calls = driver.calls();
    assert_eq!(calls.len(), 1, "read must not retry: {calls:?}");
    assert!(calls[0].1.get("delivery_mode").is_none());
}

/// Driver-shaped `clipboard_read` result: status sentence in the text
/// layer, payload (when the driver returned one) in `structuredContent.text`.
fn clipboard_read_result(message: &str, payload: Option<&str>) -> Value {
    let mut sc = json!({
        "types": ["Text", "UnicodeText", "HTML Format", "PNG"],
        "has_text": payload.is_some(),
    });
    if let Some(text) = payload {
        sc["text"] = json!(text);
        sc["length"] = json!(text.chars().count());
    }
    json!({
        "content": [{ "type": "text", "text": message }],
        "structuredContent": sc,
        "isError": false
    })
}

const CLIPBOARD_TEXT_REQUESTED_MESSAGE: &str =
    "Clipboard read succeeded (4 available type(s); text requested)";

/// The model reads the text layer first: the requested clipboard string must
/// be there, with a size marker, while `structuredContent` stays intact.
#[tokio::test]
async fn clipboard_read_text_layer_carries_the_clipboard_text() {
    let payload = "merhaba dünya\nsecond line ✓";
    let fixture = clipboard_read_result(CLIPBOARD_TEXT_REQUESTED_MESSAGE, Some(payload));
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![Ok(fixture.clone())]);

    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "clipboard_read",
        json!({ "include_text": true }),
        false,
    )
    .await
    .unwrap();

    assert_eq!(res["isError"], false);
    let text = res["content"][0]["text"].as_str().unwrap();
    assert!(
        text.starts_with(CLIPBOARD_TEXT_REQUESTED_MESSAGE),
        "driver message must stay first: {text}"
    );
    assert!(text.contains(payload), "clipboard text missing: {text}");
    assert!(
        text.contains(&format!(
            "--- clipboard text ({} chars) ---",
            payload.chars().count()
        )),
        "size marker missing: {text}"
    );
    assert!(!text.contains("[truncated"), "short payload: {text}");
    assert_eq!(
        res["structuredContent"], fixture["structuredContent"],
        "structuredContent must stay byte-identical"
    );
    assert_eq!(res["content"].as_array().unwrap().len(), 1);
}

/// No payload key, or `include_text: false`: the driver sentence is the
/// whole text layer, byte for byte.
#[tokio::test]
async fn clipboard_read_without_payload_or_request_keeps_driver_message() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![
        // `include_text: true` but a binary/image-only read (no `text` key).
        Ok(clipboard_read_result(
            "Clipboard read succeeded (4 available type(s); text requested)",
            None,
        )),
        // Text payload present, but the caller opted out.
        Ok(clipboard_read_result(
            "Clipboard read succeeded (4 available type(s); text not requested)",
            Some("secret-ish clipboard body"),
        )),
        // Argument omitted and the driver never claimed to return text.
        Ok(clipboard_read_result(
            "Clipboard read succeeded (4 available type(s); text not requested)",
            None,
        )),
    ]);

    for args in [
        json!({ "include_text": true }),
        json!({ "include_text": false }),
        json!({}),
    ] {
        let res = execute_computer_tool(&mut state, &mut driver, "clipboard_read", args, false)
            .await
            .unwrap();
        let text = res["content"][0]["text"].as_str().unwrap();
        assert!(
            !text.contains("--- clipboard text"),
            "no clipboard block expected: {text}"
        );
        assert_eq!(res["content"].as_array().unwrap().len(), 1);
    }
}

/// Missing `include_text` falls back to the driver's own wording: when it
/// says "text requested" the payload is surfaced, matching call 1 above.
#[tokio::test]
async fn clipboard_read_unspecified_follows_driver_wording() {
    let payload = "pano içeriği";
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![Ok(clipboard_read_result(
        CLIPBOARD_TEXT_REQUESTED_MESSAGE,
        Some(payload),
    ))]);

    let res = execute_computer_tool(&mut state, &mut driver, "clipboard_read", json!({}), false)
        .await
        .unwrap();
    let text = res["content"][0]["text"].as_str().unwrap();
    assert!(text.contains(payload), "{text}");
    assert!(
        text.contains(&format!(
            "--- clipboard text ({} chars) ---",
            payload.chars().count()
        )),
        "{text}"
    );
}

/// A driver that already embedded the payload gets no second copy, and the
/// transform stays out of non-clipboard tools and error results.
#[tokio::test]
async fn clipboard_read_does_not_duplicate_already_embedded_text() {
    let payload = "already echoed by the driver";
    let embedded = clipboard_read_result(
        &format!("Clipboard read succeeded (1 available type(s)): {payload}"),
        Some(payload),
    );
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![
        Ok(embedded),
        // Error result: never touched.
        Ok(json!({
            "content": [{ "type": "text", "text": "clipboard_unavailable: locked" }],
            "structuredContent": { "text": "should not surface", "error_code": "clipboard_unavailable" },
            "isError": true
        })),
        Ok(clipboard_read_result(
            CLIPBOARD_TEXT_REQUESTED_MESSAGE,
            Some("typed text"),
        )),
    ]);

    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "clipboard_read",
        json!({ "include_text": true }),
        false,
    )
    .await
    .unwrap();
    let text = res["content"][0]["text"].as_str().unwrap();
    assert_eq!(text.matches(payload).count(), 1, "{text}");
    assert!(!text.contains("--- clipboard text"), "{text}");

    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "clipboard_read",
        json!({ "include_text": true }),
        false,
    )
    .await
    .unwrap();
    let text = res["content"][0]["text"].as_str().unwrap();
    assert_eq!(text, "clipboard_unavailable: locked", "{text}");

    // Same payload on a non-clipboard tool stays in `structuredContent`.
    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_cursor_position",
        json!({}),
        false,
    )
    .await
    .unwrap();
    let text = res["content"][0]["text"].as_str().unwrap();
    assert!(!text.contains("typed text"), "{text}");
    assert_eq!(text, CLIPBOARD_TEXT_REQUESTED_MESSAGE, "{text}");
}

/// A payload above the bound is excerpted and the omission is stated.
#[tokio::test]
async fn clipboard_read_truncation_is_marked() {
    let payload: String = "0123456789".repeat(500); // 5000 chars
    let total = payload.chars().count();
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![Ok(clipboard_read_result(
        CLIPBOARD_TEXT_REQUESTED_MESSAGE,
        Some(payload.as_str()),
    ))]);

    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "clipboard_read",
        json!({ "include_text": true }),
        false,
    )
    .await
    .unwrap();
    let text = res["content"][0]["text"].as_str().unwrap();
    let header = format!("--- clipboard text ({total} chars) ---");
    assert!(text.contains(&header), "{text}");
    let body = &text[text.find(&header).unwrap() + header.len()..];
    let excerpt = body
        .split_once("\n…[truncated:")
        .expect("truncation marker")
        .0
        .trim_start_matches('\n');
    assert_eq!(excerpt.chars().count(), MAX_CLIPBOARD_TEXT_CHARS);
    assert_eq!(excerpt, &payload[..MAX_CLIPBOARD_TEXT_CHARS]);
    assert!(
        body.contains(&format!(
            "…[truncated: {} chars]",
            total - MAX_CLIPBOARD_TEXT_CHARS
        )),
        "{body}"
    );
    assert!(
        text.chars().count() < total,
        "the text layer must stay bounded: {}",
        text.chars().count()
    );
    assert_eq!(
        res["structuredContent"]["text"].as_str().unwrap(),
        payload,
        "the full payload stays in structuredContent"
    );
}

/// The no-token write refusal keeps the guard intact but states the
/// exact one-line fix (token source + foreground follow-up).
#[tokio::test]
async fn coordinate_type_text_refusal_names_the_one_line_fix() {
    let mut state = ComputerMiddlewareState::new_for_mock_tests();
    let mut driver = MockDriver::with_responses(vec![Ok(edge_window_state_payload(
        1797123428894416,
        "s00000001",
    ))]);

    let _ = execute_computer_tool(
        &mut state,
        &mut driver,
        "get_window_state",
        json!({ "pid": 7700, "window_id": 132144 }),
        true,
    )
    .await
    .unwrap();

    let res = execute_computer_tool(
        &mut state,
        &mut driver,
        "type_text",
        json!({ "pid": 7700, "window_id": 132144, "x": 400, "y": 300, "text": "hello" }),
        true,
    )
    .await
    .unwrap();

    assert_eq!(res["isError"], true);
    assert_eq!(
        res["structuredContent"]["error_code"],
        "coordinate_write_refused"
    );
    let txt = res["content"][0]["text"].as_str().unwrap();
    assert!(txt.contains("element_token"), "token source missing: {txt}");
    assert!(
        txt.contains("delivery_mode"),
        "foreground follow-up not named: {txt}"
    );
    assert!(txt.contains("get_window_state"), "{txt}");
    assert_eq!(
        driver.calls().len(),
        1,
        "refusal must never reach the driver"
    );
}

#[test]
fn native_element_zero_size_and_outside_window_are_classified() {
    use visibility::classify_native_element_visibility;
    let wb = Some(Rect {
        x: 100.0,
        y: 100.0,
        w: 800.0,
        h: 600.0,
    });
    assert_eq!(
        classify_native_element_visibility(
            Rect {
                x: 200.0,
                y: 200.0,
                w: 0.0,
                h: 20.0
            },
            wb,
            "Button"
        ),
        Some(OffscreenReason::ZeroSize)
    );
    assert_eq!(
        classify_native_element_visibility(
            Rect {
                x: 20.0,
                y: 200.0,
                w: 40.0,
                h: 20.0
            },
            wb,
            "Button"
        ),
        Some(OffscreenReason::OutsideWindow)
    );
    assert_eq!(
        classify_native_element_visibility(
            Rect {
                x: 20.0,
                y: 200.0,
                w: 40.0,
                h: 20.0
            },
            wb,
            "MenuItem"
        ),
        None
    );
}

// ---------------------------------------------------------------------
// Live desktop probe (opt-in, excluded from the default gate): proves
// on a real Windows desktop that `force_window_foreground` actually
// raises a foreign process's window (`GetForegroundWindow()` really
// changes) and that `inspect_window_visibility` sees minimized and
// occluded windows. Run with
// `cargo nextest run -p kumo-mcp --run-ignored ignored-only -E 'test(live_win_focus)'`.

/// Kills the child process on drop, so a failed assertion in the live
/// probe cannot leave a notepad behind.
#[cfg(windows)]
struct KillChild(std::process::Child);

#[cfg(windows)]
impl Drop for KillChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(windows)]
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct LiveRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn GetForegroundWindow() -> isize;
    fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
    fn GetWindowRect(hwnd: isize, rect: *mut LiveRect) -> i32;
    fn SetWindowPos(
        hwnd: isize,
        insert_after: isize,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        flags: u32,
    ) -> i32;
}

#[cfg(windows)]
#[tokio::test]
#[ignore = "live: needs a real Windows desktop"]
async fn live_win_focus_foreground_minimize_and_occlusion() {
    use std::time::{Duration, Instant};

    /// Spawn `exe` and wait for a visible top-level window owned by its
    /// PID; `None` means no desktop session (skip, do not fail).
    async fn spawn_window_owner(exe: &str) -> Option<(KillChild, isize)> {
        let child = std::process::Command::new(exe)
            .spawn()
            .map_err(|err| eprintln!("live_win_focus: spawning {exe} failed: {err}"))
            .ok()?;
        let child = KillChild(child);
        let pid = child.0.id();
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Some(hwnd) = win_focus::find_visible_window_for_pid(pid) {
                return Some((child, hwnd));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        eprintln!("live_win_focus: no visible window for {exe} pid {pid}; skipping");
        None
    }

    let Some((first, hwnd_first)) = spawn_window_owner("notepad.exe").await else {
        eprintln!("live_win_focus: notepad unavailable; nothing to verify here");
        return;
    };
    eprintln!(
        "live_win_focus: first hwnd=0x{hwnd_first:X} pid={}",
        first.0.id()
    );

    // 1) Real foreground activation of a foreign window.
    let outcome = win_focus::force_window_foreground(hwnd_first).await;
    let fg = unsafe { GetForegroundWindow() };
    eprintln!(
        "live_win_focus: force_window_foreground -> {outcome:?}, GetForegroundWindow()=0x{fg:X}"
    );
    assert_eq!(outcome, win_focus::ForegroundOutcome::Foreground);
    assert_eq!(fg, hwnd_first, "GetForegroundWindow() must be the target");

    let focused = win_focus::inspect_window_visibility(hwnd_first);
    eprintln!("live_win_focus: foreground inspect = {focused:?}");
    assert!(focused.valid && focused.is_visible && focused.is_foreground);
    assert!(!focused.is_minimized);

    // 2) Minimize detection. A minimized window keeps WS_VISIBLE and can
    // even stay `GetForegroundWindow()` when nothing else is active (the
    // overlay windows are no-activate), so only the minimize flag is
    // asserted here.
    unsafe {
        ShowWindow(hwnd_first, 6); // SW_MINIMIZE
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    let minimized = win_focus::inspect_window_visibility(hwnd_first);
    eprintln!("live_win_focus: minimized inspect = {minimized:?}");
    assert!(minimized.is_minimized, "minimize must be detected");

    // 3) Occlusion detection: restore, then cover the exact same rect
    // with a second real window raised to the foreground.
    let restored = win_focus::force_window_foreground(hwnd_first).await;
    eprintln!("live_win_focus: restore -> {restored:?}");
    assert_eq!(restored, win_focus::ForegroundOutcome::Foreground);

    let Some((second, hwnd_second)) = spawn_window_owner("notepad.exe").await else {
        eprintln!("live_win_focus: second notepad unavailable; occlusion not verified");
        return;
    };
    let mut rect = LiveRect::default();
    unsafe {
        GetWindowRect(hwnd_first, &mut rect);
        // SWP_NOZORDER: geometry only, z-order is set by activation below.
        SetWindowPos(
            hwnd_second,
            0,
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            0x0004,
        );
    }
    let raised = win_focus::force_window_foreground(hwnd_second).await;
    eprintln!(
        "live_win_focus: second hwnd=0x{hwnd_second:X} pid={} force_window_foreground -> {raised:?}",
        second.0.id()
    );
    assert_eq!(raised, win_focus::ForegroundOutcome::Foreground);
    assert_eq!(unsafe { GetForegroundWindow() }, hwnd_second);

    tokio::time::sleep(Duration::from_millis(400)).await;
    let occluded = win_focus::inspect_window_visibility(hwnd_first);
    eprintln!("live_win_focus: occluded inspect = {occluded:?}");
    assert!(
        !occluded.is_foreground,
        "covered window must not be foreground"
    );
    assert!(
        occluded.occluded_by.is_some() || occluded.overlap_ratio_pct >= 25,
        "occlusion must be reported: {:?}",
        occluded
    );
    eprintln!("live_win_focus: all live checks passed");
}


/// The Phase-1 semantic surface: `computer_act` / `computer_find` /
/// `computer_check` / `computer_say`, plus adaptive settle and browser
/// routing.
mod semantic_surface {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use serde_json::{json, Value};

    use super::super::{
        execute_computer_tool, execute_computer_tool_with_route, ComputerMiddlewareState,
        RawDriverInvoker, SemanticRoute,
    };

    /// Driver stub keyed by tool name: `get_window_state` always answers with
    /// the same tree, `list_windows` with the same window list, every other
    /// verb pops the next scripted response (default `ok`).
    #[derive(Default)]
    struct SemanticDriver {
        calls: Arc<Mutex<Vec<(String, Value)>>>,
        captions: Arc<Mutex<Vec<String>>>,
        tree: Value,
        windows: Vec<Value>,
        verbs: Arc<Mutex<VecDeque<Result<Value, String>>>>,
        browser: Arc<Mutex<VecDeque<Result<Value, String>>>>,
    }

    impl SemanticDriver {
        fn new(tree: Value, windows: Vec<Value>, verbs: Vec<Result<Value, String>>) -> Self {
            Self {
                tree,
                windows,
                verbs: Arc::new(Mutex::new(verbs.into())),
                ..Self::default()
            }
        }

        fn with_browser(mut self, responses: Vec<Result<Value, String>>) -> Self {
            self.browser = Arc::new(Mutex::new(responses.into()));
            self
        }

        fn calls(&self) -> Vec<(String, Value)> {
            self.calls.lock().unwrap().clone()
        }

        fn calls_of(&self, tool: &str) -> Vec<Value> {
            self.calls()
                .into_iter()
                .filter(|(name, _)| name == tool)
                .map(|(_, args)| args)
                .collect()
        }

        fn captions(&self) -> Vec<String> {
            self.captions.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl RawDriverInvoker for SemanticDriver {
        async fn invoke_raw(&mut self, tool_name: &str, args: Value) -> Result<Value, String> {
            self.calls
                .lock()
                .unwrap()
                .push((tool_name.to_string(), args));
            match tool_name {
                "get_window_state" => Ok(self.tree.clone()),
                "list_windows" => Ok(json!({
                    "content": [{ "type": "text", "text": "windows" }],
                    "structuredContent": { "windows": self.windows },
                    "isError": false
                })),
                _ => {
                    let mut queue = self.verbs.lock().unwrap();
                    if queue.is_empty() {
                        Ok(json!({
                            "content": [{ "type": "text", "text": "ok" }],
                            "isError": false
                        }))
                    } else {
                        queue.pop_front().expect("checked non-empty")
                    }
                }
            }
        }

        async fn invoke_browser(
            &mut self,
            server_id: &str,
            tool_name: &str,
            args: Value,
        ) -> Result<Value, String> {
            self.calls
                .lock()
                .unwrap()
                .push((tool_name.to_string(), args));
            let mut queue = self.browser.lock().unwrap();
            if queue.is_empty() {
                return Err(format!(
                    "browser surface '{server_id}' has no channel on this dispatch path"
                ));
            }
            queue.pop_front().expect("checked non-empty")
        }

        fn check_takeover(&self, _tool_name: &str) -> Option<String> {
            None
        }

        fn note_caption(&self, caption: &str) {
            self.captions.lock().unwrap().push(caption.to_string());
        }
    }

    const RAW_REVISION: u64 = 1797123428894416;
    const SNAPSHOT: &str = "s00000001";

    /// A small non-browser window: one `Kaydet` button (or two when
    /// `duplicate`), an `Ara` edit, and a Turkish password-named edit whose
    /// `is_password` is explicitly false (so only the label rule can reject
    /// it).
    fn tree(duplicate: bool, raw_revision: u64) -> Value {
        let mut elements = vec![
            json!({
                "element_index": 1,
                "element_token": format!("{SNAPSHOT}:1"),
                "role": "Button",
                "label": "Kaydet",
                "is_password": false,
                "frame": { "x": 100, "y": 100, "w": 80, "h": 30 }
            }),
            json!({
                "element_index": 2,
                "element_token": format!("{SNAPSHOT}:2"),
                "role": "Edit",
                "label": "Ara",
                "is_password": false,
                "frame": { "x": 100, "y": 40, "w": 200, "h": 28 }
            }),
            json!({
                "element_index": 3,
                "element_token": format!("{SNAPSHOT}:3"),
                "role": "Edit",
                "label": "Şifre",
                "is_password": false,
                "frame": { "x": 100, "y": 80, "w": 200, "h": 28 }
            }),
        ];
        if duplicate {
            elements.push(json!({
                "element_index": 4,
                "element_token": format!("{SNAPSHOT}:4"),
                "role": "Button",
                "label": "Kaydet",
                "is_password": false,
                "frame": { "x": 100, "y": 200, "w": 80, "h": 30 }
            }));
        }
        json!({
            "content": [{ "type": "text", "text": "tree" }],
            "structuredContent": {
                "pid": 7700,
                "window_id": 132144,
                "snapshot_id": SNAPSHOT,
                "ui_tree_revision": raw_revision,
                "window_bounds": { "x": 0, "y": 0, "width": 900, "height": 600 },
                "elements": elements,
            },
            "isError": false
        })
    }

    fn window_list(raw_revision: u64) -> Vec<Value> {
        vec![json!({
            "pid": 7700,
            "window_id": 132144,
            "title": "Notlar",
            "class_name": "Notepad",
            "ui_tree_revision": raw_revision,
        })]
    }

    fn window() -> Value {
        json!({ "pid": 7700, "window_id": 132144 })
    }

    fn ok_result(text: &str) -> Value {
        json!({ "content": [{ "type": "text", "text": text }], "isError": false })
    }

    fn error_result(text: &str) -> Value {
        json!({ "content": [{ "type": "text", "text": text }], "isError": true })
    }

    /// One fresh read so the middleware cache holds the tree before the act
    /// batch runs (a token/description target needs a cached snapshot).
    async fn seed_cache(
        state: &mut ComputerMiddlewareState,
        driver: &mut SemanticDriver,
        target: &str,
    ) -> Value {
        execute_computer_tool(
            state,
            driver,
            "computer_find",
            json!({ "target": target, "window": window() }),
            false,
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn act_three_steps_stops_at_the_first_failure_and_observes_once() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SemanticDriver::new(
            tree(false, RAW_REVISION),
            window_list(RAW_REVISION),
            vec![
                Ok(ok_result("clicked")),
                Ok(error_result("type_text refused by the driver")),
                Ok(ok_result("never-runs")),
            ],
        );
        let seeded = seed_cache(&mut state, &mut driver, "Ara").await;
        let token = seeded["structuredContent"]["element_token"]
            .as_str()
            .expect("a unique token")
            .to_string();
        let reads_before = driver.calls_of("get_window_state").len();

        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "computer_act",
            json!({
                "intent": "kaydet",
                "window": window(),
                "steps": [
                    { "verb": "click", "target": "650,560", "caption": "Kaydet'e bas" },
                    { "verb": "type_text", "target": token, "text": "merhaba" },
                    { "verb": "press_key", "keys": "Enter" }
                ]
            }),
            false,
        )
        .await
        .unwrap();

        assert_eq!(res["isError"], true, "{res}");
        assert_eq!(res["structuredContent"]["stopped_at_step"], 2);
        assert_eq!(res["structuredContent"]["executed"], 2, "{res}");
        assert_eq!(res["structuredContent"]["planned"], 3);
        assert_eq!(
            res["structuredContent"]["observed"], true,
            "the consolidated observation ran: {res}"
        );
        assert!(
            res["structuredContent"]["observation"]["snapshot_id"] == SNAPSHOT,
            "{}",
            res["structuredContent"]
        );
        // The third step never fired, and the failed one is named.
        assert_eq!(driver.calls_of("press_key").len(), 0);
        assert_eq!(driver.calls_of("click").len(), 1);
        assert_eq!(driver.calls_of("type_text").len(), 1);
        // ONE consolidated re-read for the whole batch (plus the seed read).
        assert_eq!(
            driver.calls_of("get_window_state").len(),
            reads_before + 1,
            "the batch must not walk the tree per step"
        );
        let text = res["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("2/3 adım yürütüldü"), "{text}");
        assert!(text.contains("2. adımda durdu"), "{text}");
        assert_eq!(
            driver.captions().first().map(String::as_str),
            Some("Kaydet'e bas")
        );
        assert_eq!(driver.captions().last().map(String::as_str), Some(""));
    }

    #[tokio::test]
    async fn act_refuses_to_reuse_a_token_whose_last_action_was_unverified() {
        // The baseline: one real read maps the window's raw revision onto the
        // small counter the settle compares against.
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver = SemanticDriver::new(
            tree(false, RAW_REVISION),
            window_list(RAW_REVISION),
            Vec::new(),
        );
        let found = seed_cache(&mut state, &mut driver, "Kaydet").await;
        assert_eq!(found["structuredContent"]["found"], true, "{found}");
        assert_eq!(
            found["structuredContent"]["element_token"],
            format!("{SNAPSHOT}:1")
        );

        // Two clicks on the same token: the settle sees the SAME revision
        // (the enumeration reports the revision the read already recorded),
        // so the first action is Unverified and the second reuse is refused.
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "computer_act",
            json!({
                "window": window(),
                "steps": [
                    { "verb": "click", "target": "s00000001:1" },
                    { "verb": "click", "target": "s00000001:1" },
                    { "verb": "press_key", "keys": "Enter" }
                ]
            }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], true, "{res}");
        assert_eq!(res["structuredContent"]["stopped_at_step"], 2);
        assert_eq!(
            res["structuredContent"]["results"][1]["error_code"],
            "unverified_token_repeat_refused",
            "{}",
            res["structuredContent"]
        );
        assert_eq!(
            res["structuredContent"]["unverified_tokens"],
            json!([format!("{SNAPSHOT}:1")])
        );
        assert_eq!(driver.calls_of("click").len(), 1, "no blind repeat");
        assert_eq!(driver.calls_of("press_key").len(), 0);
        // Every settle tick is a light poll, and the batch still walked the
        // tree exactly once.
        assert_eq!(state.last_read_cost().full_tree_reads, 1);
        assert!(state.last_read_cost().light_polls >= 3);
        assert!(state.is_unverified_token("s00000001:1"));
    }

    #[tokio::test]
    async fn find_returns_a_token_when_unique_and_candidates_when_ambiguous() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver =
            SemanticDriver::new(tree(false, RAW_REVISION), window_list(RAW_REVISION), Vec::new());
        let unique = execute_computer_tool(
            &mut state,
            &mut driver,
            "computer_find",
            json!({ "target": "Kaydet", "window": window() }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(unique["structuredContent"]["unique"], true, "{unique}");
        assert_eq!(
            unique["structuredContent"]["element_token"],
            format!("{SNAPSHOT}:1")
        );
        assert_eq!(unique["structuredContent"]["role"], "Button");
        assert_eq!(unique["structuredContent"]["label"], "Kaydet");
        assert_eq!(unique["structuredContent"]["rect"]["w"], 80.0);
        assert_eq!(unique["structuredContent"]["candidates"], json!([]));
        // The Turkish password-named edit is rejected by the label rule and
        // that count is always reported.
        assert_eq!(unique["structuredContent"]["rejected_sensitive"], 1);
        assert_eq!(driver.calls_of("get_window_state").len(), 1);

        // Two identical `Kaydet` buttons: no token, the scored set instead.
        let mut duplicate =
            SemanticDriver::new(tree(true, RAW_REVISION), window_list(RAW_REVISION), Vec::new());
        let ambiguous = execute_computer_tool(
            &mut state,
            &mut duplicate,
            "computer_find",
            json!({ "target": "Kaydet", "window": window() }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(ambiguous["structuredContent"]["unique"], false);
        assert_eq!(ambiguous["structuredContent"]["found"], false);
        assert_eq!(ambiguous["structuredContent"]["element_token"], Value::Null);
        let candidates = ambiguous["structuredContent"]["candidates"]
            .as_array()
            .expect("candidate list");
        // Both `Kaydet` buttons survive as equal top candidates; a zero-score
        // survivor (`Ara`) rides along but is not in the ambiguity band.
        let kaydet: Vec<&Value> = candidates
            .iter()
            .filter(|candidate| candidate["label"] == "Kaydet")
            .collect();
        assert_eq!(kaydet.len(), 2, "{candidates:?}");
        assert!(kaydet.iter().all(|candidate| candidate["is_margin"] == true));
        assert!(
            candidates.len() <= 24,
            "the candidate set is capped at 24: {candidates:?}"
        );
        assert_eq!(ambiguous["structuredContent"]["rejected_sensitive"], 1);
        let text = ambiguous["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("belirsiz"), "{text}");
        assert!(text.contains("3 aday"), "{text}");
    }

    #[tokio::test]
    async fn check_answers_only_with_an_exact_selector_and_never_dumps_the_tree() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver =
            SemanticDriver::new(tree(false, RAW_REVISION), window_list(RAW_REVISION), Vec::new());

        // No exact selector: null answer, a decider is needed, the digest is
        // bounded.
        let vague = execute_computer_tool(
            &mut state,
            &mut driver,
            "computer_check",
            json!({ "question": "Kaydet düğmesi var mı?", "window": window() }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(vague["structuredContent"]["answer"], Value::Null, "{vague}");
        assert_eq!(vague["structuredContent"]["needs_decider"], true);
        let digest = &vague["structuredContent"]["digest"];
        assert_eq!(digest["elements"], 3);
        assert!(digest["roles"]
            .as_array()
            .is_some_and(|rows| rows.len() <= 8));
        assert!(
            vague["content"][0]["text"]
                .as_str()
                .is_some_and(|text| text.contains("needs_decider")),
            "{vague}"
        );
        assert!(
            !vague["content"][0]["text"]
                .as_str()
                .is_some_and(|text| text.contains("element_token")),
            "a digest never carries the tree: {vague}"
        );

        // The deterministic form answers.
        let present = execute_computer_tool(
            &mut state,
            &mut driver,
            "computer_check",
            json!({ "question": "role=Button label=\"Kaydet\" var mı?", "window": window() }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(present["structuredContent"]["answer"], true, "{present}");
        assert_eq!(present["structuredContent"]["needs_decider"], false);
        assert_eq!(present["structuredContent"]["selector"]["role"], "Button");

        // The absence form answers `true` for an element that is not there.
        let absent = execute_computer_tool(
            &mut state,
            &mut driver,
            "computer_check",
            json!({ "question": "role=Button label=\"Sil\" yok mu?", "window": window() }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(absent["structuredContent"]["answer"], true, "{absent}");
        assert_eq!(
            absent["structuredContent"]["selector"]["expect_present"],
            false
        );
    }

    #[tokio::test]
    async fn say_publishes_a_capped_caption_and_never_calls_the_driver() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver =
            SemanticDriver::new(tree(false, RAW_REVISION), window_list(RAW_REVISION), Vec::new());
        let long = "a".repeat(300);
        let res = execute_computer_tool(
            &mut state,
            &mut driver,
            "computer_say",
            json!({ "text": format!("  {long}  "), "target_ref": "s00000001:1" }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], false);
        assert_eq!(res["structuredContent"]["narrated"], true);
        assert_eq!(
            res["structuredContent"]["target_ref"], "s00000001:1",
            "the ref is echoed, never resolved"
        );
        let captions = driver.captions();
        assert_eq!(captions.len(), 1);
        assert_eq!(captions[0].chars().count(), 200, "capped at 200 chars");
        assert!(
            driver.calls().is_empty(),
            "narration must not touch the driver: {:?}",
            driver.calls()
        );
        assert_eq!(state.last_read_cost().total(), 0, "no read cost at all");

        // Whitespace-only text is refused, not narrated.
        let refused = execute_computer_tool(
            &mut state,
            &mut driver,
            "computer_say",
            json!({ "text": "   " }),
            false,
        )
        .await
        .unwrap();
        assert_eq!(refused["isError"], true);
        assert_eq!(refused["structuredContent"]["error_code"], "invalid_text");
    }

    #[tokio::test]
    async fn act_routes_a_prose_click_to_the_browser_and_notes_the_desktop_fallback() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver =
            SemanticDriver::new(tree(false, RAW_REVISION), window_list(RAW_REVISION), Vec::new())
                .with_browser(vec![
                    Ok(ok_result("browser clicked")),
                    Err("browser tab closed".into()),
                ]);
        // One seed read so a prose target is resolvable on the desktop path
        // after the browser attempt fails.
        let _ = seed_cache(&mut state, &mut driver, "Kaydet").await;
        let reads_before = driver.calls_of("get_window_state").len();
        let res = execute_computer_tool_with_route(
            &mut state,
            &mut driver,
            "computer_act",
            json!({
                "window": window(),
                "steps": [
                    { "verb": "click", "target": "Kaydet düğmesi" },
                    { "verb": "click", "target": "Kaydet" }
                ]
            }),
            false,
            Some(SemanticRoute::Browser { server_id: "browser-ccddeeff".to_string() }),
        )
        .await
        .unwrap();
        assert_eq!(res["structuredContent"]["executed"], 2, "{res}");
        assert_eq!(
            res["structuredContent"]["routes"][0]["tool"],
            "browser_click"
        );
        assert_eq!(driver.calls_of("browser_click").len(), 2, "both steps tried");
        // Step 1 was answered by the browser; step 2 fell back to exactly one
        // desktop click (the step was not dropped).
        assert_eq!(driver.calls_of("click").len(), 1);
        let text = res["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains("masaüstü yoluna düşüldü"),
            "the fallback is stated in the text: {text}"
        );
        assert_eq!(driver.calls_of("get_window_state").len(), reads_before + 1);
    }

    #[tokio::test]
    async fn act_falls_back_to_the_desktop_when_the_browser_channel_is_unavailable() {
        // No browser channel at all: the desktop path answers, with a note —
        // the step is never dropped.
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver =
            SemanticDriver::new(tree(false, RAW_REVISION), window_list(RAW_REVISION), Vec::new());
        let _ = seed_cache(&mut state, &mut driver, "Kaydet").await;
        let res = execute_computer_tool_with_route(
            &mut state,
            &mut driver,
            "computer_act",
            json!({ "window": window(), "steps": [{ "verb": "click", "target": "Kaydet" }] }),
            false,
            Some(SemanticRoute::Browser { server_id: "browser-ccddeeff".to_string() }),
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], false, "{res}");
        assert_eq!(driver.calls_of("browser_click").len(), 1);
        assert_eq!(
            driver.calls_of("click").len(),
            1,
            "the desktop path really fired: {:?}",
            driver.calls()
        );
        let text = res["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("çağrılamadı"), "{text}");
        assert!(text.contains("masaüstü yoluna düşüldü"), "{text}");
    }

    #[tokio::test]
    async fn find_routes_to_the_browser_and_falls_back_to_the_desktop_read() {
        let mut state = ComputerMiddlewareState::new_for_mock_tests();
        let mut driver =
            SemanticDriver::new(tree(false, RAW_REVISION), window_list(RAW_REVISION), Vec::new())
                .with_browser(vec![Ok(ok_result("- button \"Kaydet\" [ref=e5]"))]);
        let res = execute_computer_tool_with_route(
            &mut state,
            &mut driver,
            "computer_find",
            json!({ "target": "Kaydet", "window": window() }),
            false,
            Some(SemanticRoute::Browser { server_id: "browser-ccddeeff".to_string() }),
        )
        .await
        .unwrap();
        assert_eq!(res["structuredContent"]["surface"], "browser", "{res}");
        assert_eq!(
            res["structuredContent"]["browser_server"],
            "browser-ccddeeff"
        );
        let text = res["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("tarayıcı yolu"), "{text}");
        assert_eq!(
            driver.calls_of("get_window_state").len(),
            0,
            "the browser answered: no desktop tree walk"
        );

        // A failing browser find falls back to the desktop read with the note.
        let mut driver =
            SemanticDriver::new(tree(false, RAW_REVISION), window_list(RAW_REVISION), Vec::new())
                .with_browser(vec![Err("no browser session".into())]);
        let fallback = execute_computer_tool_with_route(
            &mut state,
            &mut driver,
            "computer_find",
            json!({ "target": "Kaydet", "window": window() }),
            false,
            Some(SemanticRoute::Browser { server_id: "browser-ccddeeff".to_string() }),
        )
        .await
        .unwrap();
        assert_eq!(fallback["structuredContent"]["surface"], "desktop");
        assert_eq!(fallback["structuredContent"]["unique"], true);
        assert!(
            fallback["structuredContent"]["route_note"]
                .as_str()
                .is_some_and(|note| note.contains("masaüstü okumasına düşüldü")),
            "{fallback}"
        );
        assert_eq!(driver.calls_of("get_window_state").len(), 1);
    }
}
