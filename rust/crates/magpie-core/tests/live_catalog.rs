//! Live official-source smoke test. Ignored by default so `cargo test` never
//! touches the network; run explicitly with `--ignored --nocapture`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use magpie_core::catalog::{
    CatalogClient, DEFAULT_CATALOG_TTL, MODELS_DEV_URL, PARTNERS_URL, PLUGINS_TAGGED_SOURCES,
    cache_key_for_url,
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
