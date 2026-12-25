//! Phase 1 config-schema compatibility tests (lossless round-trip, secrets).

use std::fs;
use std::path::PathBuf;

use serde_json::Value;

use magpie_core::{
    SETTINGS_FIELD_TAGS, Settings, load_caller_keys, load_gateway_file, load_library, load_logins,
    load_plugins, load_providers, load_settings, save_settings,
};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

fn read_value(path: &PathBuf) -> Value {
    serde_json::from_str(&fs::read_to_string(path).expect("read fixture")).expect("fixture json")
}

#[test]
fn settings_v015447_46_keys_round_trip() {
    let dir = tempfile::tempdir().expect("tempdir");
    let original = read_value(&fixture("settings_v015447_46.json"));
    let object = original.as_object().expect("object");
    assert_eq!(object.len(), 46);

    let loaded = load_settings(&fixture("settings_v015447_46.json")).expect("load");
    assert!(loaded.extra.is_empty(), "no unknown keys in this fixture");
    let out = dir.path().join("settings.json");
    save_settings(&out, &loaded).expect("save");

    let saved: Value =
        serde_json::from_str(&fs::read_to_string(&out).expect("read")).expect("json");
    assert_eq!(
        saved, original,
        "46-key v0.1.5447 sample must round-trip exactly"
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&out).expect("metadata").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "settings.json must be written 0600");
    }
}

#[test]
fn settings_full_346_tags_round_trip() {
    let dir = tempfile::tempdir().expect("tempdir");
    let original = read_value(&fixture("settings_full_346.json"));
    let object = original.as_object().expect("object");
    assert_eq!(object.len(), 346, "fixture covers all 346 tags");
    assert_eq!(Settings::known_field_count(), 346);

    for tag in SETTINGS_FIELD_TAGS {
        assert!(object.contains_key(tag), "fixture missing tag {tag}");
    }

    let loaded = load_settings(&fixture("settings_full_346.json")).expect("load");
    assert!(loaded.extra.is_empty());
    let out = dir.path().join("settings.json");
    save_settings(&out, &loaded).expect("save");
    let saved: Value =
        serde_json::from_str(&fs::read_to_string(&out).expect("read")).expect("json");
    assert_eq!(saved, original, "all 346 fields must round-trip exactly");
}

#[test]
fn settings_unknown_future_keys_are_preserved() {
    let dir = tempfile::tempdir().expect("tempdir");
    let original = read_value(&fixture("settings_unknown_extra.json"));
    let loaded = load_settings(&fixture("settings_unknown_extra.json")).expect("load");
    assert_eq!(loaded.extra.len(), 2);
    assert!(loaded.extra.contains_key("futureFlag"));
    assert!(loaded.extra.contains_key("unknownNumber"));
    assert_eq!(loaded.theme.as_deref(), Some("dark"));

    let out = dir.path().join("settings.json");
    save_settings(&out, &loaded).expect("save");
    let saved: Value =
        serde_json::from_str(&fs::read_to_string(&out).expect("read")).expect("json");
    assert_eq!(saved, original);
}

#[test]
fn missing_settings_file_yields_defaults() {
    let dir = tempfile::tempdir().expect("tempdir");
    let loaded = load_settings(&dir.path().join("settings.json")).expect("load");
    assert_eq!(loaded, Settings::default());
    assert!(loaded.extra.is_empty());
}

#[test]
fn providers_document_round_trips_losslessly() {
    let original = read_value(&fixture("providers_sanitized.json"));
    let loaded = load_providers(&fixture("providers_sanitized.json")).expect("load");
    assert_eq!(loaded.providers.as_ref().map(Vec::len), Some(1));
    assert_eq!(loaded.groups.as_ref().map(Vec::len), Some(1));
    assert_eq!(loaded.searches.as_ref().map(Vec::len), Some(1));
    assert_eq!(loaded.plugin_left.as_ref().map(Vec::len), Some(1));
    assert_eq!(loaded.deleted.as_ref().map(Vec::len), Some(1));

    let provider = &loaded.providers.as_ref().expect("providers")[0];
    assert_eq!(provider.id.as_deref(), Some("synthetic"));
    assert!(provider.extra.is_empty(), "all 173 provider tags are typed");
    let provider_debug = format!("{provider:?}");
    assert!(provider_debug.contains("Provider"));
    assert!(
        !provider_debug.contains("key:"),
        "provider Debug must not print keys"
    );
    assert!(
        !provider_debug.contains("secret"),
        "provider Debug must not print secrets"
    );
    assert!(!format!("{loaded:?}").contains("synthetic-caller-secret"));

    let saved = serde_json::to_value(&loaded).expect("serialize");
    assert_eq!(saved, original, "providers.json must round-trip exactly");
}

#[test]
fn plugins_library_logins_and_gateway_documents_round_trip() {
    let plugins_original = read_value(&fixture("plugins_sanitized.json"));
    let plugins = load_plugins(&fixture("plugins_sanitized.json")).expect("plugins");
    assert_eq!(plugins.plugins.as_ref().map(Vec::len), Some(1));
    assert_eq!(
        serde_json::to_value(&plugins).expect("serialize"),
        plugins_original
    );

    let library_original = read_value(&fixture("library_sanitized.json"));
    let library = load_library(&fixture("library_sanitized.json")).expect("library");
    assert!(library.plugins_offered.is_some());
    assert!(library.skills.is_some());
    assert!(library.extra.contains_key("futureField"));
    assert_eq!(
        serde_json::to_value(&library).expect("serialize"),
        library_original
    );

    let logins_original = read_value(&fixture("logins_sanitized.json"));
    let logins = load_logins(&fixture("logins_sanitized.json")).expect("logins");
    assert_eq!(logins.len(), 1);
    let login_debug = format!("{:?}", logins[0]);
    assert!(login_debug.contains("SavedLogin"));
    assert!(
        !login_debug.contains("auth:"),
        "login Debug must not print auth"
    );
    assert!(
        !login_debug.contains("profile:"),
        "login Debug must not print profile"
    );
    assert_eq!(
        serde_json::to_value(&logins).expect("serialize"),
        logins_original
    );

    let dir = tempfile::tempdir().expect("tempdir");
    let gateway = load_gateway_file(&dir.path().join("gateway.json")).expect("gateway");
    assert_eq!(gateway, Default::default());
}

#[test]
fn caller_keys_preserve_extra_fields_and_mask_secrets() {
    let keys = load_caller_keys(&fixture("caller_keys_sanitized.json")).expect("load");
    assert_eq!(keys.len(), 2);
    assert_eq!(keys[0].id, "key-synthetic-1");
    assert!(keys[0].lan);
    assert_eq!(keys[0].name, "Synthetic LAN key");
    assert_eq!(keys[0].secret, "synthetic-caller-secret-0001");
    assert_eq!(
        keys[0].extra.get("limit").and_then(Value::as_u64),
        Some(100_000)
    );
    assert!(keys[0].extra.contains_key("futureField"));
    assert!(!keys[1].lan);
    assert!(keys[1].extra.is_empty());

    let debug = format!("{:?}", keys[0]);
    assert!(!debug.contains("synthetic-caller-secret-0001"));
    assert!(debug.contains("syn…0001"));

    let original = read_value(&fixture("caller_keys_sanitized.json"));
    let saved = serde_json::to_value(&keys).expect("serialize");
    assert_eq!(saved, original, "caller-keys.json must round-trip exactly");

    let missing = load_caller_keys(&PathBuf::from("/nonexistent/magpie/caller-keys.json"))
        .expect("missing yields empty");
    assert!(missing.is_empty());
}

#[test]
fn parse_errors_do_not_echo_secret_values() {
    let dir = tempfile::tempdir().expect("tempdir");
    let broken = dir.path().join("caller-keys.json");
    fs::write(
        &broken,
        r#"[{"id":"k","secret":"super-secret-value-1234567890","lan":true"#,
    )
    .expect("write");
    let error = load_caller_keys(&broken).expect_err("must fail");
    let message = format!("{error}");
    assert!(!message.contains("super-secret-value-1234567890"));
    assert!(message.contains("failed to parse"));
}
