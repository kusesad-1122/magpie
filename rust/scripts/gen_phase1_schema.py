#!/usr/bin/env python3
"""Generate MagpieRS Phase 1 config schemas and sanitized fixtures from the
upstream Go struct definitions (read-only source of truth).

Outputs:
  rust/crates/magpie-core/src/settings.rs
  rust/crates/magpie-core/src/providers.rs
  rust/crates/magpie-core/src/library.rs
  rust/crates/magpie-core/src/plugins.rs
  rust/crates/magpie-core/src/logins.rs
  rust/crates/magpie-core/tests/fixtures/*.json
"""
from __future__ import annotations

import json
import re
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
SRC = REPO / "rust/crates/magpie-core/src"
FIX = REPO / "rust/crates/magpie-core/tests/fixtures"

KEYWORDS = {
    "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn",
    "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref",
    "return", "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe",
    "use", "where", "while", "async", "await", "dyn", "abstract", "become", "box", "do",
    "final", "macro", "override", "priv", "typeof", "unsized", "virtual", "yield", "try",
}


def snake(name: str) -> str:
    s = re.sub(r"([a-z0-9])([A-Z])", r"\1_\2", name)
    s = re.sub(r"([A-Z]+)([A-Z][a-z])", r"\1_\2", s)
    s = s.lower()
    if s in KEYWORDS:
        s += "_"
    if s and s[0].isdigit():
        s = "f_" + s
    return s


def parse_struct(path: Path, name: str):
    src = path.read_text(errors="replace")
    m = re.search(r"type\s+" + re.escape(name) + r"\s+struct\s*\{", src)
    if not m:
        raise SystemExit(f"struct {name} not found in {path}")
    i = m.end() - 1
    depth = 0
    j = i
    while j < len(src):
        if src[j] == "{":
            depth += 1
        elif src[j] == "}":
            depth -= 1
            if depth == 0:
                break
        j += 1
    body = src[i + 1 : j]
    fields = []
    for raw in body.splitlines():
        line = raw.strip()
        if not line or line.startswith("//"):
            continue
        tm = re.search(r"`([^`]*)`", line)
        if not tm:
            continue
        pre = line[: tm.start()].strip()
        pm = re.match(r"^([A-Za-z_][A-Za-z0-9_]*)\s+(.+)$", pre)
        if not pm:
            continue
        jm = re.search(r'json:"([^"]*)"', tm.group(1))
        if not jm:
            continue
        tag = jm.group(1)
        if tag == "-" or tag.startswith("-,"):
            continue
        tag_name = tag.split(",")[0]
        if not tag_name:
            continue
        fields.append((pm.group(1), pm.group(2).strip(), tag_name))
    return fields


SIMPLE = {
    "string": "String",
    "bool": "bool",
    "int": "i64",
    "int64": "i64",
    "float64": "f64",
    "[]string": "Vec<String>",
    "[]int": "Vec<i64>",
    "[]bool": "Vec<bool>",
    "map[string]string": "BTreeMap<String, String>",
    "map[string]bool": "BTreeMap<String, bool>",
    "map[string]int": "BTreeMap<String, i64>",
    "map[string]float64": "BTreeMap<String, f64>",
    "map[string][]string": "BTreeMap<String, Vec<String>>",
    "map[string]map[string]bool": "BTreeMap<String, BTreeMap<String, bool>>",
    "map[string]map[string]int": "BTreeMap<String, BTreeMap<String, i64>>",
    "map[string]map[string]string": "BTreeMap<String, BTreeMap<String, String>>",
}

SETTINGS_NAMED = {
    "OTel": "OtelConfig",
    "[]NamedProxy": "Vec<NamedProxy>",
    "[]redact.Rule": "Vec<RedactRule>",
    "*SessionReads": "SessionReads",
    "map[string]AgentCompact": "BTreeMap<String, AgentCompact>",
    "[]ProviderGroup": "Vec<ProviderGroup>",
    "map[string]ClientLook": "BTreeMap<String, ClientLook>",
    "[]UsageClear": "Vec<UsageClear>",
    "map[string]ModelPrice": "BTreeMap<String, ModelPrice>",
    "SkydivePrefs": "SkydivePrefs",
    "*fonts.Face": "FontFace",
    "*int": "i64",
    "*bool": "bool",
    "*float64": "f64",
    "*string": "String",
}


def settings_type(go_type: str) -> str:
    t = go_type.strip()
    if t in SIMPLE:
        return SIMPLE[t]
    if t in SETTINGS_NAMED:
        return SETTINGS_NAMED[t]
    raise SystemExit(f"unmapped Settings type: {t!r}")


def generic_type(go_type: str) -> str:
    t = go_type.strip()
    if t in SIMPLE:
        return SIMPLE[t]
    if t in ("time.Time", "*time.Time"):
        return "String"
    if t == "json.RawMessage":
        return "Value"
    if t.startswith("*"):
        return generic_type(t[1:])
    if t.startswith("[]*") or t.startswith("[]"):
        return "Vec<Value>"
    if t.startswith("map["):
        return "BTreeMap<String, Value>"
    return "Value"


def sample_for(go_type: str, nested=None):
    t = go_type.strip()
    if t.startswith("*"):
        t = t[1:]
    if t == "string":
        return "synthetic"
    if t == "bool":
        return True
    if t in ("int", "int64"):
        return 1
    if t == "float64":
        return 0.5
    if t == "[]string":
        return ["a"]
    if t == "[]int":
        return [1]
    if t == "[]bool":
        return [True]
    if t == "map[string]string":
        return {"k": "v"}
    if t == "map[string]bool":
        return {"k": True}
    if t == "map[string]int":
        return {"k": 1}
    if t == "map[string]float64":
        return {"k": 0.5}
    if t == "map[string][]string":
        return {"k": ["a"]}
    if t == "map[string]map[string]bool":
        return {"k": {"k": True}}
    if t == "map[string]map[string]int":
        return {"k": {"k": 1}}
    if t == "map[string]map[string]string":
        return {"k": {"k": "v"}}
    if t in ("time.Time", "json.RawMessage"):
        return "2026-01-01T00:00:00Z" if t == "time.Time" else {"synthetic": True}
    if nested is not None and t in nested:
        return {tag: sample_for(ft, nested) for _, ft, tag in nested[t]}
    if t.startswith("[]"):
        return [{"synthetic": True}]
    if t.startswith("map["):
        return {"k": {"synthetic": True}}
    return {"synthetic": True}


def render_struct(name: str, fields, type_fn, doc: str, extra: bool = True, debug: str = "derive") -> str:
    lines = [f"/// {doc}", "#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]"]
    if debug == "derive":
        lines[-1] = "#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]"
    lines.append(f"pub struct {name} {{")
    used = set()
    for go_name, go_type, tag in fields:
        rust_name = snake(go_name)
        if rust_name in used:
            raise SystemExit(f"duplicate field {rust_name} in {name}")
        used.add(rust_name)
        rt = type_fn(go_type)
        lines.append(f'    #[serde(rename = "{tag}", default, skip_serializing_if = "Option::is_none")]')
        lines.append(f"    pub {rust_name}: Option<{rt}>,")
    if extra:
        lines.append("    /// Unknown or newer fields kept for lossless round-trip.")
        lines.append("    #[serde(flatten)]")
        lines.append("    pub extra: BTreeMap<String, Value>,")
    lines.append("}")
    return "\n".join(lines)


HEADER = """// @generated by rust/scripts/gen_phase1_schema.py from the upstream Go structs.
// Source: {source}
// Do not edit by hand; re-run the generator after the upstream baseline moves.

use std::collections::BTreeMap;

use serde::{{Deserialize, Serialize}};
use serde_json::Value;
"""


def main() -> None:
    settings_fields = parse_struct(REPO / "internal/settings/settings.go", "Settings")
    assert len(settings_fields) == 346, len(settings_fields)
    assert len({t for _, _, t in settings_fields}) == 346

    nested_defs = {
        "SessionReads": (REPO / "internal/settings/settings.go", "SessionReads", "SessionReads"),
        "ProviderGroup": (REPO / "internal/settings/settings.go", "ProviderGroup", "ProviderGroup"),
        "AgentCompact": (REPO / "internal/settings/settings.go", "AgentCompact", "AgentCompact"),
        "ClientLook": (REPO / "internal/settings/settings.go", "ClientLook", "ClientLook"),
        "UsageClear": (REPO / "internal/settings/settings.go", "UsageClear", "UsageClear"),
        "ModelPrice": (REPO / "internal/settings/settings.go", "ModelPrice", "ModelPrice"),
        "SkydivePrefs": (REPO / "internal/settings/settings.go", "SkydivePrefs", "SkydivePrefs"),
        "NamedProxy": (REPO / "internal/settings/proxies.go", "NamedProxy", "NamedProxy"),
        "OTel": (REPO / "internal/settings/otel.go", "OTel", "OtelConfig"),
        "Rule": (REPO / "internal/redact/rules.go", "Rule", "RedactRule"),
        "Face": (REPO / "internal/fonts/fonts.go", "Face", "FontFace"),
    }
    nested_fields = {}
    for key, (path, go_name, rust_name) in nested_defs.items():
        nested_fields[key] = parse_struct(path, go_name)

    out = [HEADER.format(source="internal/settings/settings.go + otel.go + proxies.go, internal/redact/rules.go, internal/fonts/fonts.go")]
    for key, (_, _, rust_name) in nested_defs.items():
        out.append(render_struct(rust_name, nested_fields[key], lambda t: generic_type(t), f"Mirror of Go `{key}` in the upstream settings schema."))
        out.append("")
    out.append("/// JSON tags covered by [`Settings`] (346 at BASE_UPSTREAM_SHA).")
    out.append("pub const SETTINGS_FIELD_TAGS: [&str; 346] = [")
    for i in range(0, 346, 6):
        chunk = ", ".join(f'"{t}"' for _, _, t in settings_fields[i : i + 6])
        out.append(f"    {chunk},")
    out.append("];\n")
    out.append(render_struct("Settings", settings_fields, settings_type, "Upstream `internal/settings.Settings` (all 346 JSON tags at BASE_UPSTREAM_SHA). Every field is optional so an explicitly present `false`/`0`/`\"\"` round-trips, and unknown keys land in `extra`.", extra=True, debug="manual"))
    out.append("")
    out.append("""impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Settings carries secrets (GitHubToken, UpdateHookToken, LANKey, ...):
        // never print field values through Debug.
        f.debug_struct("Settings")
            .field("known_fields", &SETTINGS_FIELD_TAGS.len())
            .field("extra_keys", &self.extra.len())
            .finish()
    }
}
""")
    (SRC / "settings.rs").write_text("\n".join(out) + "\n")

    # ---- providers.rs ----
    provider_fields = parse_struct(REPO / "internal/provider/provider.go", "Provider")
    file_fields = parse_struct(REPO / "internal/provider/provider.go", "file")
    group_fields = parse_struct(REPO / "internal/provider/group.go", "Group")
    search_fields = parse_struct(REPO / "internal/provider/search_api.go", "SearchAPI")
    left_fields = parse_struct(REPO / "internal/provider/plugin_left.go", "LeftRecord")
    deleted_fields = parse_struct(REPO / "internal/provider/rename.go", "Deleted")

    pout = [HEADER.format(source="internal/provider/provider.go + group.go + search_api.go + plugin_left.go + rename.go")]
    pout.append(render_struct("Provider", provider_fields, generic_type, "Upstream `provider.Provider` (176 JSON tags). Complex nested records stay `Value` for lossless round-trip.", debug="manual"))
    pout.append("")
    pout.append("""impl std::fmt::Debug for Provider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Provider carries API keys and cloud secrets: never print them.
        f.debug_struct("Provider")
            .field("id", &self.id)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl Provider {
    /// API key of the primary account (never log this value).
    pub fn api_key(&self) -> &str {
        self.key.as_deref().unwrap_or("")
    }

    /// Base URL for OpenAI Chat Completions, if configured.
    pub fn chat_base(&self) -> Option<&str> {
        self.chat.as_deref().filter(|value| !value.is_empty())
    }

    /// Base URL for the OpenAI Responses API, if configured.
    pub fn responses_base(&self) -> Option<&str> {
        self.responses.as_deref().filter(|value| !value.is_empty())
    }

    /// Base URL for Anthropic Messages, if configured.
    pub fn anthropic_base(&self) -> Option<&str> {
        self.anthropic.as_deref().filter(|value| !value.is_empty())
    }

    /// Base URL for Gemini generateContent, if configured.
    pub fn gemini_base(&self) -> Option<&str> {
        self.gemini.as_deref().filter(|value| !value.is_empty())
    }

    /// Whether the provider is switched off.
    pub fn is_off(&self) -> bool {
        self.off.unwrap_or(false)
    }

    /// Model ids advertised by this provider.
    pub fn model_ids(&self) -> Vec<String> {
        self.models.clone().unwrap_or_default()
    }
}
""")
    pout.append(render_struct("RoutingGroup", group_fields, generic_type, "Mirror of Go `provider.Group` (routing group)."))
    pout.append("")
    pout.append(render_struct("SearchApi", search_fields, generic_type, "Mirror of Go `provider.SearchAPI`."))
    pout.append("")
    pout.append(render_struct("LeftRecord", left_fields, generic_type, "Mirror of Go `provider.LeftRecord` (pluginLeft entries)."))
    pout.append("")
    pout.append(render_struct("DeletedRecord", deleted_fields, generic_type, "Mirror of Go `provider.Deleted`."))
    pout.append("")
    file_named = {"[]Provider": "Vec<Provider>", "[]Group": "Vec<RoutingGroup>", "[]SearchAPI": "Vec<SearchApi>", "[]LeftRecord": "Vec<LeftRecord>", "[]Deleted": "Vec<DeletedRecord>"}
    pout.append(render_struct("ProvidersConfig", file_fields, lambda t: file_named.get(t, generic_type(t)), "Upstream `providers.json` document (`provider.file`).", debug="manual"))
    pout.append("")
    pout.append("""impl std::fmt::Debug for ProvidersConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProvidersConfig")
            .field("providers", &self.providers.as_ref().map_or(0, Vec::len))
            .field("groups", &self.groups.as_ref().map_or(0, Vec::len))
            .finish_non_exhaustive()
    }
}
""")
    (SRC / "providers.rs").write_text("\n".join(pout) + "\n")

    # ---- library.rs ----
    library_fields = parse_struct(REPO / "internal/library/library.go", "Library")
    lout = [HEADER.format(source="internal/library/library.go")]
    lout.append(render_struct("LibraryConfig", library_fields, generic_type, "Upstream `library.json` document (`library.Library`)."))
    (SRC / "library.rs").write_text("\n".join(lout) + "\n")

    # ---- plugins.rs ----
    entry_fields = parse_struct(REPO / "internal/plugin/store.go", "Entry")
    plugs_config = [("Plugins", "[]Entry", "plugins")]
    pout2 = [HEADER.format(source="internal/plugin/store.go (Entry, List)")]
    pout2.append(render_struct("PluginEntry", entry_fields, generic_type, "Upstream `plugin.Entry` in plugins.json."))
    pout2.append("")
    pout2.append(render_struct("PluginsConfig", plugs_config, lambda t: "Vec<PluginEntry>" if t == "[]Entry" else generic_type(t), "Upstream `plugins.json` document (`plugin.List`)."))
    (SRC / "plugins.rs").write_text("\n".join(pout2) + "\n")

    # ---- logins.rs ----
    login_fields = parse_struct(REPO / "internal/provider/logins.go", "savedLogin")
    gout = [HEADER.format(source="internal/provider/logins.go (savedLogin)")]
    gout.append(render_struct("SavedLogin", login_fields, generic_type, "Upstream `savedLogin` entry in logins.json (secrets stay in `auth`/`profile`).", debug="manual"))
    gout.append("")
    gout.append("""impl std::fmt::Debug for SavedLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // auth/profile carry credentials; print identity fields only.
        f.debug_struct("SavedLogin")
            .field("agent", &self.agent)
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}
""")
    (SRC / "logins.rs").write_text("\n".join(gout) + "\n")

    # ---- fixtures ----
    FIX.mkdir(parents=True, exist_ok=True)
    settings_by_tag = {tag: go_type for _, go_type, tag in settings_fields}

    def build_settings(keys):
        obj = {}
        for k in keys:
            obj[k] = sample_for(settings_by_tag[k], nested_fields)
        return obj

    local_keys = [
        "agentCompacts", "agentContexts", "agentSuffix", "chinaMirror", "codexAgentsV1",
        "codexAsyncCompact", "codexAsyncCompactPercent", "codexSubagentModel", "compactAt",
        "currency", "desktopIsolated", "desktopIsolatedClaudeChosen", "desktopLongest",
        "desktopSubagentEffort", "desktopSubagentModel", "dockSettled", "hiddenModels",
        "imageGen", "keepAwake", "keepAwakeDisplay", "lan", "lanKey", "lanKeyId", "lang",
        "modelAPIs", "modelImages", "modelOutputs", "modelPrices", "modelTiers",
        "noAutoDownload", "noAutoUpdate", "otel", "pickedModels", "picksJoin",
        "pluginCheckins", "pluginOptions", "quotaLeft", "sessionReads", "textSize", "theme",
        "tray", "trayUsageEvery", "updateEvery", "window", "windowAt", "workbuddyCheckin",
    ]
    missing = [k for k in local_keys if k not in settings_by_tag]
    assert not missing, missing
    (FIX / "settings_v015447_46.json").write_text(json.dumps(build_settings(local_keys), indent=2, ensure_ascii=False) + "\n")
    (FIX / "settings_full_346.json").write_text(json.dumps(build_settings([t for _, _, t in settings_fields]), indent=2, ensure_ascii=False) + "\n")
    (FIX / "settings_unknown_extra.json").write_text(json.dumps({
        "theme": "dark",
        "futureFlag": {"nested": [1, 2, 3]},
        "unknownNumber": 42,
    }, indent=2) + "\n")

    def build_full(go_fields, nested=None):
        return {tag: sample_for(t, nested) for _, t, tag in go_fields}

    providers_obj = build_full(file_fields, nested_fields)
    providers_obj["providers"] = [build_full(provider_fields, nested_fields)]
    providers_obj["groups"] = [build_full(group_fields, nested_fields)]
    providers_obj["searches"] = [build_full(search_fields, nested_fields)]
    providers_obj["pluginLeft"] = [build_full(left_fields, nested_fields)]
    providers_obj["deleted"] = [build_full(deleted_fields, nested_fields)]
    (FIX / "providers_sanitized.json").write_text(json.dumps(providers_obj, indent=2, ensure_ascii=False) + "\n")

    plugins_obj = {"plugins": [build_full(entry_fields, nested_fields)], "unknownFuture": {"x": 1}}
    (FIX / "plugins_sanitized.json").write_text(json.dumps(plugins_obj, indent=2, ensure_ascii=False) + "\n")

    library_obj = build_full(library_fields, nested_fields)
    library_obj["futureField"] = {"kept": True}
    (FIX / "library_sanitized.json").write_text(json.dumps(library_obj, indent=2, ensure_ascii=False) + "\n")

    caller_keys = [
        {
            "id": "key-synthetic-1",
            "lan": True,
            "name": "Synthetic LAN key",
            "secret": "synthetic-caller-secret-0001",
            "limit": 100000,
            "futureField": {"a": 1},
        },
        {
            "id": "key-synthetic-2",
            "lan": False,
            "name": "Synthetic local key",
            "secret": "synthetic-caller-secret-0002",
        },
    ]
    (FIX / "caller_keys_sanitized.json").write_text(json.dumps(caller_keys, indent=2) + "\n")

    logins_obj = [build_full(login_fields, nested_fields)]
    (FIX / "logins_sanitized.json").write_text(json.dumps(logins_obj, indent=2, ensure_ascii=False) + "\n")

    print("generated settings.rs fields:", len(settings_fields))
    print("generated providers.rs fields:", len(provider_fields), "groups:", len(group_fields))
    print("generated library.rs fields:", len(library_fields))
    print("generated plugins.rs fields:", len(entry_fields))
    print("generated logins.rs fields:", len(login_fields))


if __name__ == "__main__":
    main()
