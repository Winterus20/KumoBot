//! The `browser_snapshot` element table the browser gate resolves `ref`s
//! from.
//!
//! Playwright's `browser_click`/`browser_drag` name their target by `ref`
//! (`{ "ref": "e5" }`), and the sert-sınıf baseline classifies what the user
//! actually presses from that element's accessible name. KumoBot therefore
//! has to keep the last snapshot's `ref -> name` map for each `browser-`
//! server: the gate reads it through
//! `ComputerControlPort::browser_elements`, and this module is the writer —
//! a `browser-` call is not a `computer-` driver dispatch, so the driver
//! gate can never fill that slot itself.
//!
//! Two rules keep the table honest:
//!
//! - only a snapshot-shaped read **changes** it. A result this parser cannot
//!   read leaves no table, and no table means no provable `ref`, so the
//!   click gate asks (fail-closed — the same direction an unknown element
//!   token gets);
//! - a page-changing call **invalidates** it. A `ref` from the previous page
//!   points at a different element on the new one, so a stale table must
//!   never resolve: the slot is emptied (server-scoped) and the next click
//!   on that `ref` asks instead of guessing.
//!
//! Everything else (`browser_take_screenshot`, a settings toggle, an
//! ordinary click) neither fills nor clears the table: it says nothing
//! about the page's elements, so it must not be allowed to widen *or*
//! destroy the evidence.

use crate::computer_gate::{BrowserElements, ComputerControlPort, ElementMeta};

/// Playwright's attribute carrying a snapshot element reference.
const REF_ATTR: &str = "ref";
/// Playwright's explicit accessible-name attribute, for a node whose name
/// does not ride the header as a quoted string.
const ARIA_LABEL_ATTR: &str = "aria-label";
/// Role token for a node whose header carries no role word.
const FALLBACK_ROLE: &str = "generic";

/// One element parsed out of a `browser_snapshot` payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SnapshotElement {
    /// Playwright's stable `ref` (`e5`) — the token a mutation call targets.
    pub(crate) reference: String,
    /// The node's role token (`button`, `textbox`), informational.
    pub(crate) role: String,
    /// The accessible name the UI shows (`Gönder`). `None` means the payload
    /// proved a `ref` but no name: the element stays in the table (its `ref`
    /// is real) and simply contributes no sert-sınıf evidence.
    pub(crate) name: Option<String>,
}

/// Browser reads whose payload is a snapshot-shaped element tree: they may
/// fill (or extend) the table.
pub(crate) fn refreshes_browser_table(raw_tool: &str) -> bool {
    matches!(raw_tool, "browser_snapshot" | "browser_find")
}

/// Browser calls that can replace the page (navigate, history, reload, tab
/// switch): every recorded `ref` belongs to a page that is gone.
///
/// `browser_click` is deliberately absent: most clicks do not navigate, and
/// treating every click as a page change would ask on the second click of
/// every ordinary flow (the "safe but unusable" failure this table exists
/// to prevent). The residual risk is a navigating click leaving refs stale;
/// Playwright keeps its own per-page ref registry and refuses a `ref` it
/// cannot resolve, so the misclassified call never reaches the page.
pub(crate) fn invalidates_browser_table(raw_tool: &str) -> bool {
    matches!(
        raw_tool,
        "browser_navigate"
            | "browser_navigate_back"
            | "browser_navigate_forward"
            | "browser_go_back"
            | "browser_go_forward"
            | "browser_reload"
            | "browser_tab_new"
            | "browser_tab_close"
            | "browser_tab_select"
    )
}

/// Records the outcome of one `browser-` call into the bot's browser-table
/// slot (`server_id` included, so a clone's table can never resolve another
/// clone's `ref`s).
///
/// `result` is `None` when the call failed: a failed read proves nothing
/// about the page, so the table is left exactly as it was.
pub(crate) fn note_browser_result(
    control: &dyn ComputerControlPort,
    bot_id: &str,
    server_id: &str,
    raw_tool: &str,
    result: Option<&str>,
) {
    if !server_id.starts_with("browser-") {
        return;
    }
    if invalidates_browser_table(raw_tool) {
        record_browser_elements(control, bot_id, server_id, Vec::new());
        return;
    }
    if !refreshes_browser_table(raw_tool) {
        return;
    }
    let Some(text) = result else {
        return;
    };
    let parsed = parse_snapshot_elements(text);
    if raw_tool == "browser_snapshot" {
        // A snapshot enumerates the whole page, so it replaces the table —
        // including with nothing at all: an unreadable snapshot means no
        // provable ref, and the next click must ask rather than reuse an
        // older page's names.
        record_browser_elements(
            control,
            bot_id,
            server_id,
            parsed.iter().map(element_meta).collect(),
        );
    } else {
        // `browser_find` reports matches, not the whole page: it may add or
        // refresh entries, never drop a `ref` the page still has.
        let mut table = control
            .browser_elements(bot_id)
            .filter(|table| table.server_id == server_id)
            .unwrap_or_default();
        for element in parsed.iter().map(element_meta) {
            match table
                .elements
                .iter_mut()
                .find(|existing| existing.element_token == element.element_token)
            {
                Some(existing) => *existing = element,
                None => table.elements.push(element),
            }
        }
        record_browser_elements(control, bot_id, server_id, table.elements);
    }
}

/// Writes one server-scoped table row.
fn record_browser_elements(
    control: &dyn ComputerControlPort,
    bot_id: &str,
    server_id: &str,
    elements: Vec<ElementMeta>,
) {
    control.note_browser_elements(
        bot_id,
        BrowserElements {
            server_id: server_id.to_string(),
            elements,
        },
    );
}

/// The gate's element shape for one parsed snapshot node.
fn element_meta(element: &SnapshotElement) -> ElementMeta {
    ElementMeta {
        element_token: element.reference.clone(),
        role: element.role.clone(),
        name: element.name.clone(),
        // A `browser_snapshot` payload carries no input-type flag, so this
        // projection cannot honestly claim "not a password field" — the
        // desktop driver's tri-state `PasswordFlag` has no browser
        // equivalent. The name-based signal (`classify_form_target`) is the
        // browser-side evidence that does exist; an unnamed password input
        // therefore reads Normal, which is why browser form writes still
        // ask under HerŞeyiSor and why the sert-sınıf table stays the second
        // line of defence there.
        is_password: false,
        value: None,
    }
}

/// Extracts every `ref -> name` pair from one `browser_snapshot` payload.
///
/// Playwright's aria snapshot is an indented tree of `- <role> "<name>"
/// [attr] [ref=eN]` lines; the nesting is irrelevant here because a `ref`
/// is unique within one snapshot. Lines that are not nodes, carry no `ref`,
/// or cannot be read are dropped silently: a partial table is still
/// evidence, and a missing entry is the asking side.
pub(crate) fn parse_snapshot_elements(text: &str) -> Vec<SnapshotElement> {
    let mut out: Vec<SnapshotElement> = Vec::new();
    for line in text.lines() {
        let Some(element) = parse_snapshot_line(line) else {
            continue;
        };
        // A `ref` is unique per snapshot; a repeated one would only shadow
        // the first (already recorded) name.
        if out.iter().any(|seen| seen.reference == element.reference) {
            continue;
        }
        out.push(element);
    }
    out
}

fn parse_snapshot_line(line: &str) -> Option<SnapshotElement> {
    let body = line
        .trim_start()
        .strip_prefix("- ")
        .or_else(|| line.trim_start().strip_prefix("* "))?;
    // Playwright writes attributes in `[...]`; everything before the first
    // bracket is the node header (role word + quoted accessible name).
    let (header, attributes) = match body.find('[') {
        Some(index) => (&body[..index], &body[index..]),
        None => (body, ""),
    };
    let reference = attribute_value(attributes, REF_ATTR)?;
    let role = header
        .trim()
        .split_whitespace()
        .next()
        .filter(|token| !token.starts_with('"') && !token.ends_with(':'))
        .unwrap_or(FALLBACK_ROLE)
        .to_string();
    let name = quoted_header_name(header).or_else(|| attribute_value(attributes, ARIA_LABEL_ATTR));
    Some(SnapshotElement {
        reference,
        role,
        name,
    })
}

/// The first quoted string of a node header (`button "Gönder"` → `Gönder`),
/// honoring a backslash-escaped quote. An unterminated quote proves no name.
fn quoted_header_name(header: &str) -> Option<String> {
    let start = header.find('"')?;
    let mut name = String::new();
    let mut escaped = false;
    for c in header[start + 1..].chars() {
        if escaped {
            name.push(c);
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '"' => {
                let name = name.trim();
                return (!name.is_empty()).then(|| name.to_string());
            }
            c => name.push(c),
        }
    }
    None
}

/// Reads `[key=value]` / `[key="value"]` out of an attribute run.
fn attribute_value(attributes: &str, key: &str) -> Option<String> {
    let needle = format!("[{key}=");
    let start = attributes.find(&needle)? + needle.len();
    let rest = &attributes[start..];
    let raw = match rest.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next().unwrap_or_default(),
        None => rest.split(']').next().unwrap_or_default(),
    };
    let value = raw.trim();
    (!value.is_empty()).then(|| value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::computer_gate::{
        ActionRecord, Clearance, ComputerAppKind, ComputerHolder, ObservationRecord,
    };
    use std::sync::Mutex;

    /// Minimal control port that only remembers the browser table — the one
    /// slot this module writes.
    struct TableOnlyPort {
        table: Mutex<Option<BrowserElements>>,
    }

    impl TableOnlyPort {
        fn seeded(elements: Vec<(&str, Option<&str>)>) -> Self {
            let table = elements
                .iter()
                .map(|(reference, name)| ElementMeta {
                    element_token: (*reference).to_string(),
                    role: "button".to_string(),
                    name: name.map(str::to_string),
                    is_password: false,
                    value: None,
                })
                .collect();
            Self {
                table: Mutex::new(Some(BrowserElements {
                    server_id: "browser-b1".to_string(),
                    elements: table,
                })),
            }
        }

        fn table(&self) -> BrowserElements {
            self.table.lock().unwrap().clone().expect("a table was written")
        }

        fn names(&self) -> Vec<(String, Option<String>)> {
            self.table()
                .elements
                .into_iter()
                .map(|element| (element.element_token, element.name))
                .collect()
        }
    }

    impl ComputerControlPort for TableOnlyPort {
        fn epoch(&self, _bot_id: &str) -> u64 {
            0
        }
        fn holder(&self, _bot_id: &str) -> ComputerHolder {
            ComputerHolder::Bot
        }
        fn needs_fresh_read(&self, _bot_id: &str) -> bool {
            false
        }
        fn parked_calls(&self, _bot_id: &str) -> u32 {
            0
        }
        fn observation(&self, _bot_id: &str) -> Option<ObservationRecord> {
            None
        }
        fn note_observation(&self, _bot_id: &str, _observation: ObservationRecord) {}
        fn target_app_kind(&self, _bot_id: &str) -> ComputerAppKind {
            ComputerAppKind::Desktop
        }
        fn note_action(&self, _bot_id: &str, _action: ActionRecord) {}
        fn note_driver_ok(&self, _bot_id: &str) {}
        fn park_started(&self, _bot_id: &str) {}
        fn park_ended(&self, _bot_id: &str) {}
        fn browser_elements(&self, _bot_id: &str) -> Option<BrowserElements> {
            self.table.lock().unwrap().clone()
        }
        fn note_browser_elements(&self, _bot_id: &str, elements: BrowserElements) {
            *self.table.lock().unwrap() = Some(elements);
        }
        fn wait_until_free<'a>(
            &'a self,
            _bot_id: &'a str,
            _admitted_epoch: u64,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Clearance> + Send + 'a>> {
            Box::pin(async { Clearance::Granted { epoch: 0 } })
        }
    }

    #[test]
    fn snapshot_lines_parse_into_ref_name_pairs() {
        // The shape Playwright's `browser_snapshot` returns (aria snapshot):
        // indented nodes, attributes in brackets, names in quotes — Turkish
        // labels included, because that is what the sert-sınıf table reads.
        let snapshot = "\
- generic [ref=e2]:
  - banner [ref=e3]:
    - link \"KumoBot\" [ref=e4]
  - main [ref=e5]:
    - heading \"Gelen kutusu\" [level=2] [ref=e6]:
      - text: 3 yeni
    - textbox \"Ara\" [ref=e7]:
      - /placeholder: Ara
    - button \"Gönder\" [ref=e8]
    - button \"SİL VE KAPAT\" [ref=e9]
    - checkbox \"Beni hatırla\" [checked] [ref=e10]
    - button \"Aç\" [disabled] [ref=e11]
    - text: hello
";
        let parsed = parse_snapshot_elements(snapshot);
        assert_eq!(
            parsed
                .iter()
                .map(|element| (element.reference.as_str(), element.name.as_deref()))
                .collect::<Vec<_>>(),
            vec![
                ("e2", None),
                ("e3", None),
                ("e4", Some("KumoBot")),
                ("e5", None),
                ("e6", Some("Gelen kutusu")),
                ("e7", Some("Ara")),
                ("e8", Some("Gönder")),
                ("e9", Some("SİL VE KAPAT")),
                ("e10", Some("Beni hatırla")),
                ("e11", Some("Aç")),
            ],
            "every ref is kept, with the name the UI shows: {parsed:?}"
        );
        assert_eq!(parsed[0].role, "generic");
        assert_eq!(parsed[7].role, "button");
        // The tree nesting and `text:` leaves are not elements: a line with
        // no `ref` contributes nothing.
        assert!(!parsed.iter().any(|element| element.reference == "hello"));
    }

    #[test]
    fn snapshot_names_also_read_an_explicit_aria_label() {
        // Playwright normally quotes the accessible name in the header; an
        // explicit `aria-label` attribute is the fallback, never a
        // replacement for a real header name.
        let parsed = parse_snapshot_elements(
            "- button [ref=e1][aria-label=\"Yayınla\"]\n- button \"Gönder\" [ref=e2][aria-label=\"ignored\"]",
        );
        assert_eq!(parsed[0].name.as_deref(), Some("Yayınla"));
        assert_eq!(parsed[1].name.as_deref(), Some("Gönder"));
    }

    #[test]
    fn unparseable_snapshot_yields_no_elements() {
        // Fail-closed: a payload this parser cannot read contributes no
        // table at all, so a later click asks instead of guessing.
        for text in [
            "",
            "no elements here",
            "{\"elements\": []}",
            "- button [ref=]",
            "- button [ref=\"\"]",
            "- button \"Gönder\"",
            "- text: hello\n- /url: /home",
        ] {
            assert!(
                parse_snapshot_elements(text).is_empty(),
                "no provable element in {text:?}"
            );
        }
    }

    #[test]
    fn browser_tool_sets_refresh_and_invalidate_the_table() {
        // Only snapshot-shaped reads may write the table; only page-changing
        // calls may clear it; everything else must not touch it.
        for tool in ["browser_snapshot", "browser_find"] {
            assert!(refreshes_browser_table(tool), "{tool} refreshes");
            assert!(!invalidates_browser_table(tool), "{tool} does not clear");
        }
        for tool in [
            "browser_navigate",
            "browser_navigate_back",
            "browser_navigate_forward",
            "browser_go_back",
            "browser_go_forward",
            "browser_reload",
            "browser_tab_new",
            "browser_tab_close",
            "browser_tab_select",
        ] {
            assert!(invalidates_browser_table(tool), "{tool} clears the table");
        }
        for tool in [
            "browser_click",
            "browser_type",
            "browser_take_screenshot",
            "browser_wait_for",
            "browser_console_messages",
        ] {
            assert!(!refreshes_browser_table(tool), "{tool} proves no table");
            assert!(!invalidates_browser_table(tool), "{tool} keeps the table");
        }
    }

    #[test]
    fn failed_reads_and_foreign_servers_never_touch_the_table() {
        let port = TableOnlyPort::seeded(vec![("e5", Some("Sil"))]);
        // A failed snapshot (`None`) proves nothing: the recorded table
        // survives, so earlier evidence is not silently discarded.
        note_browser_result(&port, "bot_1", "browser-b1", "browser_snapshot", None);
        assert_eq!(port.names(), vec![("e5".to_string(), Some("Sil".to_string()))]);
        // A non-surface server is not this module's call at all.
        note_browser_result(
            &port,
            "bot_1",
            "github",
            "browser_snapshot",
            Some("- button \"Sil\" [ref=e9]"),
        );
        assert_eq!(port.names(), vec![("e5".to_string(), Some("Sil".to_string()))]);
        // A read that carries no table leaves it alone too.
        note_browser_result(&port, "bot_1", "browser-b1", "browser_take_screenshot", Some("img"));
        assert_eq!(port.names(), vec![("e5".to_string(), Some("Sil".to_string()))]);
    }

    #[test]
    fn a_readable_snapshot_replaces_the_table_and_navigation_empties_it() {
        let port = TableOnlyPort::seeded(vec![("e5", Some("Sil"))]);
        note_browser_result(
            &port,
            "bot_1",
            "browser-b1",
            "browser_snapshot",
            Some("- button \"Ara\" [ref=e6]"),
        );
        assert_eq!(port.table().server_id, "browser-b1");
        assert_eq!(
            port.names(),
            vec![("e6".to_string(), Some("Ara".to_string()))],
            "a snapshot enumerates the whole page, so it replaces the table"
        );

        // Navigation empties it, still server-scoped (an empty table for
        // this server, not a dropped slot: R2's resolver filters by server).
        note_browser_result(&port, "bot_1", "browser-b1", "browser_navigate", Some("ok"));
        let table = port.table();
        assert_eq!(table.server_id, "browser-b1");
        assert!(table.elements.is_empty(), "{table:?}");
    }

    #[test]
    fn browser_find_extends_instead_of_replacing() {
        let port = TableOnlyPort::seeded(vec![("e1", Some("Gönder"))]);
        note_browser_result(
            &port,
            "bot_1",
            "browser-b1",
            "browser_find",
            Some("- textbox \"Ara\" [ref=e7]"),
        );
        assert_eq!(
            port.names(),
            vec![
                ("e1".to_string(), Some("Gönder".to_string())),
                ("e7".to_string(), Some("Ara".to_string())),
            ],
            "a partial match list must not drop the refs the page still has"
        );

        // A table recorded for ANOTHER server is never merged into: it
        // proves nothing about this server's page, so this server starts
        // its own table.
        note_browser_result(
            &port,
            "bot_1",
            "browser-b2",
            "browser_find",
            Some("- button \"Sil\" [ref=e8]"),
        );
        let table = port.table();
        assert_eq!(table.server_id, "browser-b2");
        assert_eq!(table.elements.len(), 1);
        assert_eq!(table.elements[0].element_token, "e8");
    }
}
