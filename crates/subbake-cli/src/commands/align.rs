use crate::{CliError, CliResult};
use subbake_app::alignment::{self, Mode, Request};

pub fn run(args: &[String]) -> CliResult<()> {
    let bad = || CliError::usage(super::ALIGN_HELP);
    let mut reference = None;
    let mut it = args.iter();
    let subtitle = it
        .next()
        .filter(|s| !s.starts_with('-'))
        .ok_or_else(bad)?
        .into();
    let (mut mode, mut language, mut device) = ("auto", "en", "auto");
    let (mut media, mut offset, mut scale, mut output) = (None, None, None, None);
    let (mut dry, mut all, mut json) = (false, false, false);
    while let Some(arg) = it.next() {
        let mut value = || it.next().map(String::as_str).ok_or_else(bad);
        match arg.as_str() {
            "--reference" => reference = Some(value()?.into()),
            "--media" => media = Some(value()?.into()),
            "--offset" => {
                let s = value()?;
                offset = Some(
                    s.strip_suffix("ms")
                        .unwrap_or(s)
                        .parse()
                        .map_err(|_| bad())?,
                )
            }
            "--scale" => scale = Some(value()?.parse().map_err(|_| bad())?),
            "--mode" => mode = value()?,
            "--device" => device = value()?,
            "--language" => language = value()?,
            "-o" | "--output" => output = Some(std::path::PathBuf::from(value()?)),
            "--dry-run" => dry = true,
            "--accept-all" => all = true,
            "--json" => json = true,
            _ => return Err(bad()),
        }
    }
    let mode = if let Some(path) = reference {
        if media.is_some() || offset.is_some() || scale.is_some() || mode != "auto" {
            return Err(bad());
        }
        media = Some(path);
        Mode::Reference
    } else {
        match (mode, media.is_some(), offset, scale) {
            ("auto" | "shift", false, Some(offset_ms), scale) => Mode::Shift {
                offset_ms,
                scale: scale.unwrap_or(1.),
            },
            ("auto", true, None, None) => Mode::AutoSync,
            ("forced", true, None, None) if matches!(device, "cpu" | "cuda" | "auto") => {
                Mode::Forced {
                    language: language.into(),
                    device: device.into(),
                }
            }
            _ => return Err(bad()),
        }
    };
    let cancellation = crate::cancellation::CliCancellation::new()?;
    let cx = cancellation.context();
    let mut r = alignment::analyze(
        Request {
            subtitle,
            media,
            mode,
        },
        &cx,
    )?;
    if all {
        r.select(true)
    }
    let report = if dry {
        r.render()?.1
    } else {
        alignment::apply(&r, output.as_deref(), &cx)?
    };
    if json {
        println!(
            "{}",
            serde_json::json!({"preview":&*r.preview,"report":report,"decisions":r.decisions})
        )
    } else {
        for row in &r.preview.changes {
            println!(
                "{}  {}–{} → {}–{} ms  {}",
                row.segment_id,
                row.original.start_ms,
                row.original.end_ms,
                row.aligned.start_ms,
                row.aligned.end_ms,
                row.warnings.join(", ")
            )
        }
        println!(
            "Accepted {} · Flagged {} · QA errors {}",
            report.accepted, report.flagged, report.quality.errors
        );
        if let Some(path) = report.output {
            println!("Saved {}", path.display())
        }
    }
    Ok(())
}
