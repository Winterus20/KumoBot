//! Filters KumoBot's own overlay windows out of window-listing tool outputs.

/// Returns `true` if a window belongs to KumoBot's own overlay or owned PIDs.
pub fn is_kumo_overlay_window(
    class_name: Option<&str>,
    exe_or_title: &str,
    pid: Option<u32>,
    own_pids: &[u32],
) -> bool {
    if let Some(p) = pid {
        if own_pids.contains(&p) {
            return true;
        }
    }

    if let Some(cls) = class_name {
        if contains_overlay_marker(cls) {
            return true;
        }
    }

    contains_overlay_marker(exe_or_title)
}

fn contains_overlay_marker(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("kumocomputeroverlay")
        || lower.contains("kumo-overlay")
        || lower.contains("kumo_overlay")
}

/// Extracts `(pid <N>)` (case-insensitive) from a markdown line if present.
fn extract_markdown_pid(line: &str) -> Option<u32> {
    let lower = line.to_ascii_lowercase();
    let mut search_start = 0;
    while let Some(idx) = lower[search_start..].find("(pid ") {
        let num_start = search_start + idx + "(pid ".len();
        let rest = &lower[num_start..];
        if let Some(close_rel) = rest.find(')') {
            let digits = rest[..close_rel].trim();
            if let Ok(pid) = digits.parse::<u32>() {
                return Some(pid);
            }
        }
        search_start = num_start;
    }
    None
}

/// Filters a markdown window listing, dropping top-level lines that match
/// `KumoComputerOverlay` / `kumo-overlay` or `(pid <N>)` in `own_pids`, along
/// with any indented continuation lines until the next top-level line.
pub fn filter_list_windows_markdown(markdown: &str, own_pids: &[u32]) -> String {
    let had_trailing_newline = markdown.ends_with('\n');
    let mut kept = Vec::new();
    let mut skipping_continuations = false;

    for line in markdown.lines() {
        let is_blank = line.trim().is_empty();
        if is_blank {
            if skipping_continuations {
                continue;
            }
            kept.push(line);
            continue;
        }

        let is_indented = line.starts_with(' ') || line.starts_with('\t');
        if is_indented {
            if skipping_continuations {
                continue;
            }
            kept.push(line);
            continue;
        }

        let pid = extract_markdown_pid(line);
        if is_kumo_overlay_window(None, line, pid, own_pids) {
            skipping_continuations = true;
            continue;
        }

        skipping_continuations = false;
        kept.push(line);
    }

    let mut out = kept.join("\n");
    if had_trailing_newline && !out.is_empty() {
        out.push('\n');
    }
    out
}

fn json_item_is_overlay(item: &serde_json::Value, own_pids: &[u32]) -> bool {
    let Some(obj) = item.as_object() else {
        return false;
    };

    let class_name = obj
        .get("class_name")
        .or_else(|| obj.get("class"))
        .and_then(|v| v.as_str());

    let pid = obj
        .get("pid")
        .and_then(|v| v.as_u64())
        .and_then(|n| u32::try_from(n).ok());

    let mut combined = String::new();
    for key in ["title", "exe", "process", "name"] {
        if let Some(s) = obj.get(key).and_then(|v| v.as_str()) {
            if !combined.is_empty() {
                combined.push(' ');
            }
            combined.push_str(s);
        }
    }

    is_kumo_overlay_window(class_name, &combined, pid, own_pids)
}

fn filter_json_array(arr: &mut Vec<serde_json::Value>, own_pids: &[u32]) -> usize {
    let before = arr.len();
    arr.retain(|item| !json_item_is_overlay(item, own_pids));
    before - arr.len()
}

/// Filters a JSON window list (either a top-level array or an object with a
/// `"windows"` array) in place and returns the number of dropped entries.
pub fn filter_list_windows_json(value: &mut serde_json::Value, own_pids: &[u32]) -> usize {
    match value {
        serde_json::Value::Array(arr) => filter_json_array(arr, own_pids),
        serde_json::Value::Object(map) => {
            if let Some(serde_json::Value::Array(arr)) = map.get_mut("windows") {
                filter_json_array(arr, own_pids)
            } else {
                0
            }
        }
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn filters_markdown_with_continuations_and_turkish_titles() {
        let md = "\
- Çeviri ve Notlar — Defter (pid 1010)
  bounds: 0,0,800,600
- KumoComputerOverlay (pid 2020)
  bounds: 0,0,1920,1080
  z-order: topmost
- Şirket Raporu — Tarayıcı (pid 3030)
  bounds: 100,100,1200,900
- Özel Panel (pid 4040)
  child: kumo-overlay
- Arka Plan Yardımcı (pid 5050)
";
        let filtered = filter_list_windows_markdown(md, &[4040]);
        assert!(filtered.contains("Çeviri ve Notlar"));
        assert!(filtered.contains("Şirket Raporu"));
        assert!(filtered.contains("Arka Plan Yardımcı"));
        assert!(!filtered.contains("KumoComputerOverlay"));
        assert!(!filtered.contains("z-order: topmost"));
        assert!(!filtered.contains("Özel Panel"));
        assert!(!filtered.contains("child: kumo-overlay"));
    }

    #[test]
    fn preserves_skip_state_across_blank_continuation_lines() {
        let md = "\
- Normal Window (pid 1010)
  bounds: 0,0,800,600

- KumoComputerOverlay (pid 2020)
  bounds: 0,0,1920,1080

  z-order: topmost
- Another Window (pid 3030)
  bounds: 100,100,1200,900
";
        let filtered = filter_list_windows_markdown(md, &[]);
        assert!(filtered.contains("Normal Window"));
        assert!(filtered.contains("Another Window"));
        assert!(!filtered.contains("KumoComputerOverlay"));
        assert!(!filtered.contains("bounds: 0,0,1920,1080"));
        assert!(!filtered.contains("z-order: topmost"));
    }

    #[test]
    fn filters_json_array_and_windows_object() {
        let mut arr = json!([
            { "title": "İstanbul Haritası", "class_name": "Chrome_WidgetWin_1", "pid": 111 },
            { "title": "Overlay", "class_name": "KumoComputerOverlay", "pid": 222 },
            { "title": "Helper", "exe": "kumo-overlay.exe", "pid": 333 },
            { "title": "Self", "class_name": "AppWindow", "pid": 999 }
        ]);
        let dropped = filter_list_windows_json(&mut arr, &[999]);
        assert_eq!(dropped, 3);
        assert_eq!(arr.as_array().unwrap().len(), 1);
        assert_eq!(arr[0]["title"], "İstanbul Haritası");

        let mut obj = json!({
            "windows": [
                { "title": "Editör", "pid": 10 },
                { "title": "Kumo", "pid": 20 }
            ]
        });
        let dropped_obj = filter_list_windows_json(&mut obj, &[20]);
        assert_eq!(dropped_obj, 1);
        assert_eq!(obj["windows"].as_array().unwrap().len(), 1);
        assert_eq!(obj["windows"][0]["title"], "Editör");
    }
}
