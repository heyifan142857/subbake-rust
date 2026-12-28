//! Explicitly opt in to a paid run. Only the bundled dialogue is submitted.
use serde_json::{Value, json};
use std::{
    error::Error,
    fs,
    path::Path,
    time::{Duration, Instant},
};
use subbake_adapters::{
    ConfigFile,
    settings::{ResolvedSettings, SettingsOverrides},
    translation::{RuntimeReusePolicy, TranslationRequest, translate_subtitle},
};
use subbake_core::TranslationMode;
type Result<T> = std::result::Result<T, Box<dyn Error>>;
const SAMPLE: &str = include_str!("../../../benchmarks/dialogue/night-shift.srt");

async fn balance(client: &reqwest::Client, key: &str) -> Result<(String, i64)> {
    let body: Value = client
        .get("https://api.deepseek.com/user/balance")
        .bearer_auth(key)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let rows = body["balance_infos"].as_array().ok_or("no balance rows")?;
    if rows.len() != 1 {
        return Err("single currency account required".into());
    }
    let row = &rows[0];
    let amount = row["total_balance"]
        .as_str()
        .ok_or("no amount")?
        .parse::<f64>()?;
    Ok((
        row["currency"].as_str().ok_or("no currency")?.into(),
        (amount * 1e8).round() as i64,
    ))
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [flag, config, profile, mode, out] = args.as_slice() else {
        return Err(
            "usage: dialogue_bench --live CONFIG PROFILE economy|turbo|cinema NEW_DIR".into(),
        );
    };
    if flag != "--live" {
        return Err("requires explicit --live".into());
    }
    let strategy = match mode.as_str() {
        "economy" => TranslationMode::Economy,
        "turbo" => TranslationMode::Turbo,
        "cinema" => TranslationMode::Cinema,
        _ => return Err("invalid mode".into()),
    };
    let file = ConfigFile::load(Path::new(config))?;
    let (configured, _) = file.resolve(Some(profile), Default::default())?;
    let backend = configured.backend_config();
    if backend.model != "deepseek-flash"
        || backend.endpoint_url.is_some()
        || !matches!(
            backend
                .base_url
                .as_deref()
                .unwrap_or("")
                .trim_end_matches('/'),
            "https://api.deepseek.com" | "https://api.deepseek.com/v1"
        )
    {
        return Err("requires deepseek-flash on the official endpoint".into());
    }
    let key = backend.require_key()?;
    let mut overrides = SettingsOverrides::default();
    overrides.translation.mode = Some(strategy);
    let mut settings = ResolvedSettings::default().with_overrides(overrides)?;
    settings.backend = configured.backend;
    settings.translation.source_language = "English".into();
    settings.translation.target_language = "Chinese".into();
    settings.translation.max_requests = Some(30);
    settings.translation.max_tokens = Some(120000);
    settings.translation.retries = 1;
    let runtime = tokio::runtime::Runtime::new()?;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .build()?;
    let (currency, before) = runtime.block_on(balance(&client, &key))?;
    let root = Path::new(out);
    fs::create_dir(root)?;
    let tmp = tempfile::tempdir()?;
    settings.storage.runtime_dir = Some(tmp.path().join("runtime"));
    let source = tmp.path().join("night.srt");
    fs::write(&source, SAMPLE)?;
    let request = TranslationRequest {
        input_path: source,
        output_path: Some(root.join("output.srt")),
        output_language_tag: None,
        overwrite: false,
        runtime_reuse: RuntimeReusePolicy::Configured,
        settings,
    };
    eprintln!("Starting {mode}");
    let now = Instant::now();
    let result = translate_subtitle(request);
    let elapsed = now.elapsed().as_millis();
    std::thread::sleep(Duration::from_secs(2));
    let (unit, after) = runtime.block_on(balance(&client, &key))?;
    if unit != currency {
        return Err("currency changed".into());
    }
    let mut data = json!({"currency":currency,"balance_delta":(before-after) as f64/1e8,"elapsed_ms":elapsed,"mode":mode,"model":backend.model,"success":false});
    if let Ok(outcome) = &result {
        let r = &outcome.result;
        data["success"] = json!(true);
        data["usage"] = json!(r.usage);
        data["reviewed"] = json!(r.review.reviewed_lines);
        data["batches"] = json!(r.batches_translated);
        data["qa"] = json!(outcome.quality);
        data["cache_hits"] = json!(r.cache_hits);
        data["repairs"] = json!(r.model_repairs.len());
    }
    fs::write(root.join("metrics.json"), serde_json::to_vec_pretty(&data)?)?;
    result?;
    eprintln!("Completed {mode} in {elapsed} ms");
    Ok(())
}
