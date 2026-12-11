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
  full    true when ``.cargo/config.toml`` or this workflow changed,
          on ``workflow_dispatch``, when the diff base is the
          all-zero SHA, or when the git diff fails. Root
          ``Cargo.toml`` / ``Cargo.lock`` changes stay narrow when
          the CLI can prove (from the lockfile diff and a root diff
          confined to ``[workspace.dependencies]``) which external
          packages changed: the crates consuming them, plus their
          transitive dependents, run instead of the full workspace.
          Any doubt (parse failure, unconfined root diff, no direct
          consumer of a changed package) falls back to full. Pushes
          to ``main`` use the same affected scope as pull requests.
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
import copy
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


def _external_dep_name(dep_key, spec, ws_ext_by_name):
    """Real external package name for one dependency entry, or None.

    ``None`` for path dependencies (workspace-internal edges are
    handled separately) and for entries that resolve to a workspace
    crate. Workspace-inherited entries resolve through the root
    ``[workspace.dependencies]`` real package names.
    """
    if isinstance(spec, str):
        return dep_key
    if not isinstance(spec, dict) or "path" in spec:
        return None
    if spec.get("workspace") is True:
        key = str(spec.get("package", dep_key))
        return ws_ext_by_name.get(key) or ws_ext_by_name.get(dep_key) or key
    return str(spec.get("package", dep_key))


def load_graph(repo_root):
    """Parse the workspace crate graph from a checkout at ``repo_root``.

    Returns a dict with ``crate_dirs`` (name -> repo-relative dir),
    ``dep_map`` (name -> set of workspace crate names it depends on),
    ``ext_dep_map`` (name -> set of external package names it depends
    on) and ``order`` (crate names in workspace-member order).
    """
    root = Path(repo_root)
    root_manifest_path = root / "Cargo.toml"
    root_manifest = load_toml(root_manifest_path) if root_manifest_path.is_file() else {}
    workspace = root_manifest.get("workspace", {}) if isinstance(root_manifest, dict) else {}

    # [workspace.dependencies] path entries, keyed by dep key and by the
    # real package name (for renamed re-exports).
    ws_path_by_name = {}
    ws_deps = workspace.get("dependencies", {})
    ws_ext_by_name = {}
    if isinstance(ws_deps, dict):
        for dep_key, spec in ws_deps.items():
            if isinstance(spec, dict) and "path" in spec:
                rel = _norm(spec["path"])
                ws_path_by_name[dep_key] = rel
                ws_path_by_name[str(spec.get("package", dep_key))] = rel
            elif isinstance(spec, dict):
                real = str(spec.get("package", dep_key))
                ws_ext_by_name[str(dep_key)] = real
                ws_ext_by_name[real] = real
            elif isinstance(spec, str):
                ws_ext_by_name[str(dep_key)] = str(dep_key)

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

    # Pass 2: dependency edges between workspace crates, plus each
    # crate's external (non-workspace) package names — the latter map
    # lockfile version changes to the crates that consume them.
    dep_map = {name: set() for name in crate_dirs}
    ext_dep_map = {name: set() for name in crate_dirs}
    for name, member_dir in crate_dirs.items():
        for dep_key, spec in _iter_dependency_entries(manifests[member_dir]):
            target = _resolve_dep(dep_key, spec, member_dir, ws_path_by_name, dir_to_name, crate_dirs)
            if target is not None and target != name:
                dep_map[name].add(target)
                continue
            real = _external_dep_name(dep_key, spec, ws_ext_by_name)
            if real is not None and real not in crate_dirs:
                ext_dep_map[name].add(real)

    order = [dir_to_name[d] for d in member_dirs if d in dir_to_name]
    for name in sorted(crate_dirs):
        if name not in order:
            order.append(name)
    return {
        "crate_dirs": crate_dirs,
        "dep_map": dep_map,
        "ext_dep_map": ext_dep_map,
        "order": order,
    }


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
                     force_full=False, workspace_order=None,
                     ext_dep_map=None, external_changed=None):
    """Pure core: changed paths + graph -> CI outputs.

    ``event`` is the GitHub event name; ``force_full`` covers the
    all-zero/missing diff base and failed git diffs.
    ``external_changed`` is the set of external package names whose
    version changed, proven by the CLI from the lockfile diff (and a
    root-manifest diff confined to ``[workspace.dependencies]``), or
    ``None`` when unknown. When proven non-empty, root ``Cargo.toml``
    and ``Cargo.lock`` alone no longer force a full run: crates whose
    ``ext_dep_map`` intersects it seed the affected set. If no crate
    consumes a changed package directly, the scope cannot be proven
    narrow (pure transitive change) and the run falls back to full.
    """
    changed = [_norm(p) for p in changed_paths]
    order = list(workspace_order) if workspace_order else sorted(crate_dirs)
    analysed = set(external_changed) if external_changed else None

    full = bool(force_full or event == "workflow_dispatch")
    if not full:
        for p in changed:
            if p not in FULL_PATHS:
                continue
            if p in ("Cargo.toml", "Cargo.lock") and analysed:
                continue
            full = True
            break

    if full:
        affected = set(crate_dirs)
    else:
        direct = set()
        for p in changed:
            owner = owning_crate(p, crate_dirs)
            if owner is not None:
                direct.add(owner)
        seeded = True
        if analysed:
            seeded = False
            for crate, exts in (ext_dep_map or {}).items():
                if crate in crate_dirs and (set(exts) & analysed):
                    direct.add(crate)
                    seeded = True
        if analysed and not seeded:
            affected = set(crate_dirs)
            full = True
        else:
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


def git_show_file(repo_root, sha, path):
    """Return ``path`` content at ``sha`` as text, or None on failure."""
    proc = subprocess.run(
        ["git", "-C", str(repo_root), "show", f"{sha}:{path}"],
        capture_output=True,
        text=True,
    )
    return proc.stdout if proc.returncode == 0 else None


def _changed_lock_packages(repo_root, base, head):
    """External package names whose lockfile version multiset changed.

    Returns None when either side cannot be read/parsed (caller then
    falls back to a full run).
    """
    if tomllib is None:
        return None

    def signature(sha):
        text = git_show_file(repo_root, sha, "Cargo.lock")
        if text is None:
            return None
        try:
            data = tomllib.loads(text)
        except Exception:
            return None
        sig = {}
        for pkg in data.get("package", []):
            if isinstance(pkg, dict) and "name" in pkg:
                sig.setdefault(str(pkg["name"]), []).append(str(pkg.get("version", "")))
        return {name: sorted(versions) for name, versions in sig.items()}

    before, after = signature(base), signature(head)
    if before is None or after is None:
        return None
    return {
        name for name in set(before) | set(after)
        if before.get(name) != after.get(name)
    }


def _root_ws_dep_changes(repo_root, base, head):
    """Packages whose ``[workspace.dependencies]`` spec changed.

    Returns the set of real package names, but only when the root
    manifest diff is confined to that table (same keys, everything
    else identical). Returns None (caller falls back to full) on any
    other root change or parse failure.
    """
    if tomllib is None:
        return None
    texts = [git_show_file(repo_root, sha, "Cargo.toml") for sha in (base, head)]
    if any(text is None for text in texts):
        return None
    try:
        docs = [tomllib.loads(text) for text in texts]
    except Exception:
        return None
    deps = []
    for doc in docs:
        table = (doc.get("workspace") or {}).get("dependencies")
        if not isinstance(table, dict):
            return None
        deps.append(table)
    if set(deps[0]) != set(deps[1]):
        return None
    stripped = []
    for doc in docs:
        clone = copy.deepcopy(doc)
        workspace = clone.get("workspace")
        if isinstance(workspace, dict):
            workspace.pop("dependencies", None)
        stripped.append(clone)
    if stripped[0] != stripped[1]:
        return None
    names = set()
    for key in deps[0]:
        if deps[0][key] != deps[1][key]:
            for spec in (deps[0][key], deps[1][key]):
                if isinstance(spec, dict):
                    names.add(str(spec.get("package", key)))
                else:
                    names.add(str(key))
    return names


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
                        help="ref name (informational; pushes use affected scope)")
    parser.add_argument("--repo-root", default=".")
    parser.add_argument("--self-test", action="store_true",
                        help="run built-in smoke checks and exit")
    args = parser.parse_args(argv)

    if args.self_test:
        _self_test()
        return 0

    graph = load_graph(args.repo_root)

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

    # Prove which external packages changed when the diff touches the
    # lockfile or the root manifest. Any unproven piece (parse
    # failure, unconfined root diff, empty result) leaves
    # external_changed as None, which keeps the conservative full run.
    external_changed = None
    if changed and not force_full and args.event != "workflow_dispatch":
        normalised = {_norm(p) for p in changed}
        names = set()
        proven = True
        if "Cargo.lock" in normalised:
            lock_names = _changed_lock_packages(args.repo_root, args.base, args.head)
            if lock_names is None:
                proven = False
            else:
                names |= lock_names
        if proven and "Cargo.toml" in normalised:
            root_names = _root_ws_dep_changes(args.repo_root, args.base, args.head)
            if root_names is None:
                proven = False
            else:
                names |= root_names
        if proven and names:
            external_changed = names

    result = compute_affected(
        changed,
        graph["crate_dirs"],
        graph["dep_map"],
        event=args.event,
        force_full=force_full,
        workspace_order=graph["order"],
        ext_dep_map=graph.get("ext_dep_map"),
        external_changed=external_changed,
    )
    print(json.dumps(result))
    return 0


if __name__ == "__main__":
    sys.exit(main())
