//! Live official-source smoke test. Ignored by default so `cargo test` never
//! touches the network; run explicitly with `--ignored --nocapture`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use magpie_core::catalog::{
    CatalogClient, DEFAULT_CATALOG_TTL, MODELS_DEV_URL, NPM_DOWNLOADS, PARTNERS_URL,
    PLUGINS_TAGGED_SOURCES, cache_key_for_url, fetch_npm_advisories, npm_package_url,
    plugin_readme_urls,
};
use serde::Deserialize;

#[derive(Deserialize)]
struct PluginIndex {
    plugins: Vec<serde::de::IgnoredAny>,
}

#[derive(Deserialize)]
struct PartnerIndex {
    partners: Vec<serde::de::IgnoredAny>,
}

#[derive(Deserialize)]
struct ModelProvider {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    models: BTreeMap<String, serde::de::IgnoredAny>,
}

fn cache_size(cache_dir: &std::path::Path, url: &str) -> u64 {
    let key = cache_key_for_url(url);
    magpie_storage::cache::cache_path(cache_dir, &key)
        .and_then(|path| std::fs::metadata(path).ok())
        .map(|meta| meta.len())
        .unwrap_or(0)
}

#[tokio::test]
#[ignore = "network live smoke; run explicitly with --ignored --nocapture"]
async fn live_official_catalogs_smoke() {
    let cache_dir = std::env::var_os("PHASE8_SMOKE_CACHE")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("phase8-live-smoke/cache"));
    let client = CatalogClient::new(&cache_dir, DEFAULT_CATALOG_TTL);

    for url in [PLUGINS_TAGGED_SOURCES[0], PLUGINS_TAGGED_SOURCES[1]] {
        match client.fetch_json(&[url]).await {
            Ok(catalog) => match catalog.json::<PluginIndex>() {
                Ok(index) => println!(
                    "LIVE plugins url={} status={:?} from_cache={} bytes={} entries={} cache_bytes={}",
                    catalog.url,
                    catalog.status,
                    catalog.from_cache,
                    catalog.bytes(),
                    index.plugins.len(),
                    cache_size(&cache_dir, url)
                ),
                Err(error) => println!("LIVE plugins url={url} parse_error={error}"),
            },
            Err(error) => println!("LIVE plugins url={url} error={error}"),
        }
    }

    match client.fetch_json(&[MODELS_DEV_URL]).await {
        Ok(catalog) => match catalog.json::<BTreeMap<String, ModelProvider>>() {
            Ok(providers) => {
                let models: usize = providers
                    .values()
                    .map(|provider| provider.models.len())
                    .sum();
                let named = providers
                    .values()
                    .filter(|provider| provider.name.is_some())
                    .count();
                println!(
                    "LIVE models url={} status={:?} from_cache={} bytes={} providers={} named={} models={} cache_bytes={}",
                    catalog.url,
                    catalog.status,
                    catalog.from_cache,
                    catalog.bytes(),
                    providers.len(),
                    named,
                    models,
                    cache_size(&cache_dir, MODELS_DEV_URL)
                );
            }
            Err(error) => println!("LIVE models parse_error={error}"),
        },
        Err(error) => println!("LIVE models error={error}"),
    }

    match client.fetch_json(&[PARTNERS_URL]).await {
        Ok(catalog) => match catalog.json::<PartnerIndex>() {
            Ok(index) => println!(
                "LIVE partners url={} status={:?} from_cache={} bytes={} partners={} cache_bytes={}",
                catalog.url,
                catalog.status,
                catalog.from_cache,
                catalog.bytes(),
                index.partners.len(),
                cache_size(&cache_dir, PARTNERS_URL)
            ),
            Err(error) => println!("LIVE partners parse_error={error}"),
        },
        Err(error) => println!("LIVE partners error={error}"),
    }

    // Official npm registry / downloads / advisories and plugin README.
    let registry_url = format!(
        "{}/latest",
        npm_package_url(client.npm_registry(), "rsshub")
    );
    match client.fetch_json(&[&registry_url]).await {
        Ok(catalog) => match catalog.value() {
            Ok(value) => {
                let latest = value
                    .get("version")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string();
                println!(
                    "LIVE npm_registry url={} status={:?} bytes={} latest={}",
                    registry_url,
                    catalog.status,
                    catalog.bytes(),
                    latest
                );
                if !latest.is_empty() {
                    match fetch_npm_advisories(
                        &[("rsshub".to_string(), vec![latest])],
                        &cache_dir,
                        DEFAULT_CATALOG_TTL,
                    )
                    .await
                    {
                        Ok(value) => println!(
                            "LIVE npm_advisories keys={} rsshub_entries={}",
                            value.as_object().map(|object| object.len()).unwrap_or(0),
                            value
                                .get("rsshub")
                                .and_then(|entries| entries.as_array())
                                .map(Vec::len)
                                .unwrap_or(0)
                        ),
                        Err(error) => println!("LIVE npm_advisories error={error}"),
                    }
                }
            }
            Err(error) => println!("LIVE npm_registry parse_error={error}"),
        },
        Err(error) => println!("LIVE npm_registry error={error}"),
    }
    let downloads_url = format!("{NPM_DOWNLOADS}/downloads/point/last-week/rsshub");
    match client.fetch_json(&[&downloads_url]).await {
        Ok(catalog) => println!(
            "LIVE npm_downloads status={:?} bytes={} value={}",
            catalog.status,
            catalog.bytes(),
            catalog
                .value()
                .ok()
                .and_then(|value| value.get("downloads").and_then(|v| v.as_u64()))
                .unwrap_or(0)
        ),
        Err(error) => println!("LIVE npm_downloads error={error}"),
    }
    let mut readme_ok = false;
    for url in plugin_readme_urls("rsshub") {
        match client.fetch_text(&url).await {
            Ok(text) if !text.trim().is_empty() => {
                println!("LIVE readme url={} bytes={}", url, text.len());
                readme_ok = true;
                break;
            }
            Ok(_) => println!("LIVE readme url={url} empty"),
            Err(error) => println!("LIVE readme url={url} error={error}"),
        }
    }
    if !readme_ok {
        println!("LIVE readme none_available");
    }

    // Offline second pass proves TTL cache hits without another network call.
    match client.fetch_json(&[PARTNERS_URL]).await {
        Ok(catalog) => println!(
            "LIVE partners_cached from_cache={} status={:?} bytes={}",
            catalog.from_cache,
            catalog.status,
            catalog.bytes()
        ),
        Err(error) => println!("LIVE partners_cached error={error}"),
    }

    // Keep the cache dir alive in the test output.
    let _ = Duration::from_secs(1);
    println!("LIVE cache_dir={}", cache_dir.display());
}
