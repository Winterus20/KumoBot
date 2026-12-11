#!/usr/bin/env python3
"""Compute the set of workspace crates affected by a change range.

Pure-Python (stdlib only) helper for change-aware CI. The dependency
graph is parsed from the real ``Cargo.toml`` manifests:

* workspace members come from the root ``Cargo.toml`` ``[workspace]
  members`` list (falling back to discovering ``crates/*/Cargo.toml``
  plus ``apps/*/Cargo.toml`` when the list is absent);
* a member ``Cargo.toml`` ``dependencies`` / ``dev-dependencies`` /
  ``build-dependencies`` entry (including ``[target.'...']
  .dependencies`` tables) is a crate edge when it is either a direct
  ``path`` dependency, or ``{ workspace = true }`` whose target is
  declared with a ``path`` under ``[workspace.dependencies]`` in the
  root manifest. Renames via ``package = "..."`` are honoured.

Outputs (JSON on stdout):
  crates  affected crate names (changed crates plus their transitive
          dependents), in workspace-member order
  full    true when the root ``Cargo.toml``, ``Cargo.lock``,
          ``.cargo/config.toml`` or this workflow changed, on
          ``workflow_dispatch``, on a push to ``main``, when the diff
          base is the all-zero SHA, or when the git diff fails
  drift   true when ``kumo-proto`` is affected (or full run)
  wasm    true when ``kumo-rune``, ``kumo-client`` or ``kumo-proto``
          is affected (or full run)

The pure core (:func:`compute_affected`) takes a changed-paths list
plus a crate/dependency map as inputs, so unit tests need no git and
no repository checkout. The CLI adds git diff plumbing on top.

Usage:
  python3 scripts/ci/affected.py --base <sha> --head <sha> \
      --event <push|pull_request|workflow_dispatch> \
      --branch <ref-name> --repo-root .
"""

import argparse
import json
import posixpath
import re
import subprocess
import sys
from pathlib import Path

# Changes to any of these paths can affect every crate (or the CI run
# itself), so they always trigger a full workspace run.
FULL_PATHS = frozenset(
    {
        "Cargo.toml",
        "Cargo.lock",
        ".cargo/config.toml",
        ".github/workflows/ci.yml",
    }
)

# Crates whose change requires the wasm32 check job.
WASM_CRATES = frozenset({"kumo-rune", "kumo-client", "kumo-proto"})

# The ts-rs output committed under apps/kumo-ui/src/generated is
# produced by kumo-proto tests; a change there is a proto change.
GENERATED_PREFIX = "apps/kumo-ui/src/generated/"
GENERATED_OWNER = "kumo-proto"

try:  # Python 3.11+
    import tomllib
except ModuleNotFoundError:  # pragma: no cover - exercised only on old Python
    tomllib = None


# --------------------------------------------------------------------------
# Path helpers
# --------------------------------------------------------------------------

def _norm(path):
    """Normalize a repo-relative path to posix form without a leading ./"""
    p = str(path).replace("\\", "/").strip()
    while p.startswith("./"):
        p = p[2:]
    return posixpath.normpath(p) if p not in ("", ".") else p


def _is_all_zero(sha):
    return bool(sha) and sha.strip("0") == ""


# --------------------------------------------------------------------------
# TOML loading (tomllib when available, small fallback otherwise)
# --------------------------------------------------------------------------

def load_toml(path):
    """Load a TOML file into a dict (stdlib only)."""
    if tomllib is not None:
        with open(path, "rb") as fh:
            return tomllib.load(fh)
    return _parse_toml_fallback(Path(path).read_text(encoding="utf-8"))


_KEY_VALUE_RE = re.compile(r"^([A-Za-z0-9_-]+)\s*=\s*(.*)$")
_QUOTED_RE = re.compile(r'"([^"]+)"')


def _parse_inline_table_or_string(value):
    """Fallback helper: parse `path = ".."`, `workspace = true`, etc."""
    spec = {}
    m = re.search(r'^\s*"([^"]+)"\s*$', value)
    if m:
        return m.group(1)
    if value.strip().startswith("{"):
        m = re.search(r'path\s*=\s*"([^"]+)"', value)
        if m:
            spec["path"] = m.group(1)
        m = re.search(r'package\s*=\s*"([^"]+)"', value)
        if m:
            spec["package"] = m.group(1)
        if re.search(r"workspace\s*=\s*true", value):
            spec["workspace"] = True
    return spec


def _parse_toml_fallback(text):
    """Minimal TOML reader covering the manifest shapes this repo uses.

    Only consulted on Python < 3.11 (no tomllib). Extracts exactly the
    fields the graph builder consumes: workspace.members,
    workspace.dependencies (path/workspace/package keys), package.name
    and the dependency tables (including target-specific ones).
    """
    root = {}
    section = root
    section_path = []
    collecting_members = False
    for raw in text.splitlines():
        line = raw.strip()
        if collecting_members:
            for quoted in _QUOTED_RE.findall(line):
                section.setdefault("members", []).append(quoted)
            if "]" in line:
                collecting_members = False
            continue
        if not line or line.startswith("#"):
            continue
        if line.startswith("[") and line.endswith("]") and "=" not in line:
            header = line.strip("[]").strip()
            section_path = _split_header(header)
            section = root
            for part in section_path:
                section = section.setdefault(part, {})
            continue
        m = _KEY_VALUE_RE.match(line)
        if not m:
            continue
        key, value = m.group(1), m.group(2).strip()
        if key == "members" and value.startswith("["):
            section["members"] = _QUOTED_RE.findall(value) if "]" in value else []
            collecting_members = "]" not in value
            continue
        if key == "name" and section_path == ["package"]:
            name_m = _QUOTED_RE.search(value)
            if name_m:
                section["name"] = name_m.group(1)
            continue
        if "dependencies" in section_path or section_path == ["workspace", "dependencies"]:
            section[key] = _parse_inline_table_or_string(value)
    return root


def _split_header(header):
    """Split a TOML table header, keeping quoted target keys intact."""
    parts = []
    current = ""
    in_quotes = False
    for ch in header:
        if ch == '"':
            in_quotes = not in_quotes
            current += ch
        elif ch == "." and not in_quotes:
            parts.append(current.strip().strip("'\""))
            current = ""
        else:
            current += ch
    if current.strip():
        parts.append(current.strip().strip("'\""))
    return parts


# --------------------------------------------------------------------------
# Repository graph loading
# --------------------------------------------------------------------------

_DEP_TABLES = ("dependencies", "dev-dependencies", "build-dependencies")


def _iter_dependency_entries(manifest):
    """Yield (dep_key, spec) from every dependency table in a manifest."""
    for table in _DEP_TABLES:
        entries = manifest.get(table)
        if isinstance(entries, dict):
            yield from entries.items()
    target = manifest.get("target")
    if isinstance(target, dict):
        for target_cfg in target.values():
            if isinstance(target_cfg, dict):
                for table in _DEP_TABLES:
                    entries = target_cfg.get(table)
                    if isinstance(entries, dict):
                        yield from entries.items()


def _resolve_dep(dep_key, spec, member_dir, ws_path_by_name, dir_to_name, crate_dirs):
    """Resolve one dependency entry to a workspace crate name, or None."""
    if not isinstance(spec, dict):
        return None
    real_name = spec.get("package", dep_key)
    resolved_dir = None
    if "path" in spec:
        resolved_dir = _norm(posixpath.join(member_dir, str(spec["path"])))
    elif spec.get("workspace") is True:
        resolved_dir = ws_path_by_name.get(real_name) or ws_path_by_name.get(dep_key)
    if resolved_dir is None:
        return None
    owner = dir_to_name.get(resolved_dir)
    if owner is not None:
        return owner
    # Fall back to the directory basename when it names a known crate.
    base = posixpath.basename(resolved_dir)
    if base in crate_dirs:
        return base
    if real_name in crate_dirs:
        return real_name
    return None


def load_graph(repo_root):
    """Parse the workspace crate graph from a checkout at ``repo_root``.

    Returns a dict with ``crate_dirs`` (name -> repo-relative dir),
    ``dep_map`` (name -> set of workspace crate names it depends on)
    and ``order`` (crate names in workspace-member order).
    """
    root = Path(repo_root)
    root_manifest_path = root / "Cargo.toml"
    root_manifest = load_toml(root_manifest_path) if root_manifest_path.is_file() else {}
    workspace = root_manifest.get("workspace", {}) if isinstance(root_manifest, dict) else {}

    # [workspace.dependencies] path entries, keyed by dep key and by the
    # real package name (for renamed re-exports).
    ws_path_by_name = {}
    ws_deps = workspace.get("dependencies", {})
    if isinstance(ws_deps, dict):
        for dep_key, spec in ws_deps.items():
            if isinstance(spec, dict) and "path" in spec:
                rel = _norm(spec["path"])
                ws_path_by_name[dep_key] = rel
                ws_path_by_name[str(spec.get("package", dep_key))] = rel

    members = workspace.get("members")
    member_dirs = []
    if isinstance(members, list) and members:
        member_dirs = [_norm(m) for m in members]
    else:  # discover crates/* and apps/* manifests
        for pattern in ("crates/*/Cargo.toml", "apps/*/Cargo.toml"):
            for manifest_path in sorted(root.glob(pattern)):
                member_dirs.append(_norm(manifest_path.parent.relative_to(root).as_posix()))

    # Pass 1: crate names and directories.
    crate_dirs = {}
    dir_to_name = {}
    manifests = {}
    for member_dir in member_dirs:
        manifest_path = root / member_dir / "Cargo.toml"
        if not manifest_path.is_file():
            continue
        manifest = load_toml(manifest_path)
        package = manifest.get("package", {}) if isinstance(manifest, dict) else {}
        name = package.get("name") if isinstance(package, dict) else None
        if not name:
            continue
        crate_dirs[str(name)] = member_dir
        dir_to_name[member_dir] = str(name)
        manifests[member_dir] = manifest

    # Pass 2: dependency edges between workspace crates.
    dep_map = {name: set() for name in crate_dirs}
    for name, member_dir in crate_dirs.items():
        for dep_key, spec in _iter_dependency_entries(manifests[member_dir]):
            target = _resolve_dep(dep_key, spec, member_dir, ws_path_by_name, dir_to_name, crate_dirs)
            if target is not None and target != name:
                dep_map[name].add(target)

    order = [dir_to_name[d] for d in member_dirs if d in dir_to_name]
    for name in sorted(crate_dirs):
        if name not in order:
            order.append(name)
    return {"crate_dirs": crate_dirs, "dep_map": dep_map, "order": order}


# --------------------------------------------------------------------------
# Pure affected-crate computation (no git, no filesystem)
# --------------------------------------------------------------------------

def owning_crate(path, crate_dirs):
    """Return the crate owning a repo-relative path, or None."""
    p = _norm(path)
    if p.startswith(GENERATED_PREFIX) and GENERATED_OWNER in crate_dirs:
        return GENERATED_OWNER
    best = None
    best_len = -1
    for name, crate_dir in crate_dirs.items():
        if p == crate_dir or p.startswith(crate_dir.rstrip("/") + "/"):
            if len(crate_dir) > best_len:
                best = name
                best_len = len(crate_dir)
    return best


def reverse_closure(direct, dep_map):
    """Changed crates plus every transitive dependent of them."""
    dependents = {}
    for crate, deps in dep_map.items():
        for dep in deps:
            dependents.setdefault(dep, set()).add(crate)
    affected = set(direct)
    stack = list(direct)
    while stack:
        current = stack.pop()
        for dependent in dependents.get(current, ()):
            if dependent not in affected:
                affected.add(dependent)
                stack.append(dependent)
    return affected


def compute_affected(changed_paths, crate_dirs, dep_map, *, event="pull_request",
                     is_main_push=False, force_full=False, workspace_order=None):
    """Pure core: changed paths + graph -> CI outputs.

    ``event`` is the GitHub event name; ``is_main_push`` is true only
    for a push whose branch is ``main``; ``force_full`` covers the
    all-zero/missing diff base and failed git diffs.
    """
    changed = [_norm(p) for p in changed_paths]
    order = list(workspace_order) if workspace_order else sorted(crate_dirs)

    full = bool(force_full or event == "workflow_dispatch" or is_main_push)
    if not full:
        full = any(p in FULL_PATHS for p in changed)

    if full:
        affected = set(crate_dirs)
    else:
        direct = set()
        for p in changed:
            owner = owning_crate(p, crate_dirs)
            if owner is not None:
                direct.add(owner)
        affected = reverse_closure(direct, dep_map)

    crates = [c for c in order if c in affected]
    crates += sorted(affected - set(order))

    return {
        "crates": crates,
        "full": full,
        "drift": bool(full or GENERATED_OWNER in affected),
        "wasm": bool(full or (affected & WASM_CRATES)),
    }


# --------------------------------------------------------------------------
# CLI
# --------------------------------------------------------------------------

def git_changed_paths(repo_root, base, head):
    """Return changed paths between base and head, or None on failure."""
    proc = subprocess.run(
        ["git", "-C", str(repo_root), "diff", "--name-only", base, head],
        capture_output=True,
        text=True,
    )
    if proc.returncode != 0:
        return None
    return [line.strip() for line in proc.stdout.splitlines() if line.strip()]


def _self_test():
    crate_dirs = {
        "kumo-proto": "crates/kumo-proto",
        "kumo-client": "crates/kumo-client",
        "kumo-rune": "apps/kumo-rune",
    }
    dep_map = {
        "kumo-proto": set(),
        "kumo-client": {"kumo-proto"},
        "kumo-rune": {"kumo-proto", "kumo-client"},
    }
    result = compute_affected(
        ["crates/kumo-proto/src/lib.rs"], crate_dirs, dep_map,
        workspace_order=["kumo-proto", "kumo-client", "kumo-rune"],
    )
    assert result["crates"] == ["kumo-proto", "kumo-client", "kumo-rune"], result
    assert result["drift"] and result["wasm"] and not result["full"], result
    full = compute_affected(["Cargo.toml"], crate_dirs, dep_map)
    assert full["full"] and full["drift"] and full["wasm"], full
    print(json.dumps({"self_test": True, "smoke": result}))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--base", default="", help="diff base SHA (empty/all-zero forces full)")
    parser.add_argument("--head", default="", help="diff head SHA")
    parser.add_argument("--event", default="pull_request",
                        choices=["push", "pull_request", "workflow_dispatch"])
    parser.add_argument("--branch", "--ref-name", dest="branch", default="",
                        help="ref name; a push to 'main' always runs full")
    parser.add_argument("--repo-root", default=".")
    parser.add_argument("--self-test", action="store_true",
                        help="run built-in smoke checks and exit")
    args = parser.parse_args(argv)

    if args.self_test:
        _self_test()
        return 0

    graph = load_graph(args.repo_root)
    is_main_push = args.event == "push" and args.branch == "main"

    force_full = False
    changed = []
    if args.event == "workflow_dispatch":
        pass  # compute_affected forces full for this event
    elif not args.base or not args.head or _is_all_zero(args.base):
        force_full = True
    else:
        changed = git_changed_paths(args.repo_root, args.base, args.head)
        if changed is None:
            force_full = True
            changed = []

    result = compute_affected(
        changed,
        graph["crate_dirs"],
        graph["dep_map"],
        event=args.event,
        is_main_push=is_main_push,
        force_full=force_full,
        workspace_order=graph["order"],
    )
    print(json.dumps(result))
    return 0


if __name__ == "__main__":
    sys.exit(main())
