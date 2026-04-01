use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use oximd_convert::{
    DEFAULT_MAX_CACHE_SIZE_MB, cache_clear_all, cache_get_markdown, cache_store_markdown,
    convert_path, default_cache_dir, inspect_path,
};
use oximd_core::{Options, PUBLIC_MODE_CHOICES, build_options, normalize_mode};
use rayon::prelude::*;

#[derive(Parser, Debug)]
#[command(name = "oximd", about = "oximd - PDF to Markdown Converter")]
struct Args {
    input: Option<String>,
    #[arg(short, long)]
    output: Option<String>,
    #[arg(long)]
    batch: bool,
    #[arg(long, default_value_t = 1)]
    workers: usize,
    #[arg(long)]
    no_cache: bool,
    #[arg(long, default_value = "auto", value_parser = ["off", "auto", "force"])]
    ocr: String,
    #[arg(long = "ocr-backend", default_value = "auto", value_parser = ["auto", "tesseract", "ocrmypdf"])]
    ocr_backend: String,
    #[arg(long)]
    mode: Option<String>,
    #[arg(long, value_parser = ["fast", "quality"])]
    profile: Option<String>,
    #[arg(long = "content-mode", value_parser = ["preserve", "smart", "llm"])]
    content_mode: Option<String>,
    #[arg(long)]
    preview_only: bool,
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    caps_to_headings: bool,
    #[arg(long = "no-caps-to-headings", action = clap::ArgAction::SetFalse, overrides_with = "caps_to_headings")]
    _no_caps_to_headings: bool,
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    defragment_short: bool,
    #[arg(long = "no-defragment-short", action = clap::ArgAction::SetFalse, overrides_with = "defragment_short")]
    _no_defragment_short: bool,
    #[arg(long, default_value_t = 1.15)]
    heading_size_ratio: f64,
    #[arg(long, default_value_t = 45)]
    orphan_max_len: usize,
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    remove_headers_footers: bool,
    #[arg(long = "no-remove-headers-footers", action = clap::ArgAction::SetFalse, overrides_with = "remove_headers_footers")]
    _no_remove_headers_footers: bool,
    #[arg(long)]
    insert_page_breaks: bool,
    #[arg(long)]
    export_images: bool,
    #[arg(long)]
    export_json: bool,
    #[arg(long)]
    export_chunks: bool,
    #[arg(long)]
    password: Option<String>,
    #[arg(long)]
    clear_cache: bool,
    #[arg(long)]
    setup: bool,
    #[arg(long)]
    audit: bool,
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("[ERROR] {err}");
            ExitCode::from(1)
        }
    }
}

fn run() -> Result<ExitCode, String> {
    let args = Args::parse();

    if args.setup {
        println!("{{\n  \"oximd\": {{\n    \"command\": \"oximd-mcp\"\n  }}\n}}");
        return Ok(ExitCode::SUCCESS);
    }

    if args.clear_cache {
        let cache_dir = default_cache_dir();
        cache_clear_all(&cache_dir)?;
        println!("Cleared cache at {}", cache_dir.display());
        return Ok(ExitCode::SUCCESS);
    }

    let input = args
        .input
        .as_deref()
        .ok_or_else(|| "input file or folder is required".to_string())?;
    let options = build_cli_options(&args)?;

    let input_path = PathBuf::from(input);
    if args.audit {
        return run_audit(&input_path, args.password.as_deref(), args.batch);
    }
    if args.batch {
        let folder = if input_path.is_dir() {
            input_path
        } else {
            return Err("batch mode requires a folder input".to_string());
        };
        run_batch(&folder, args.output.as_deref(), &options, &args)
    } else {
        let output_path = output_for_single(&input_path, args.output.as_deref());
        convert_one(&input_path, &output_path, &options, &args)?;
        Ok(ExitCode::SUCCESS)
    }
}

fn run_audit(input_path: &Path, password: Option<&str>, batch: bool) -> Result<ExitCode, String> {
    if batch {
        let folder = if input_path.is_dir() {
            input_path.to_path_buf()
        } else {
            return Err("batch mode requires a folder input".to_string());
        };
        let mut payload = Vec::new();
        let mut pdfs: Vec<PathBuf> = fs::read_dir(folder)
            .map_err(|err| err.to_string())?
            .filter_map(|entry| entry.ok().map(|value| value.path()))
            .filter(|path| {
                path.extension()
                    .map(|value| value.to_string_lossy().eq_ignore_ascii_case("pdf"))
                    .unwrap_or(false)
            })
            .collect();
        pdfs.sort();
        for pdf in pdfs {
            payload.push(inspect_path(&pdf.to_string_lossy(), password, 5)?);
        }
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).map_err(|err| err.to_string())?
        );
        return Ok(ExitCode::SUCCESS);
    }

    let info = inspect_path(&input_path.to_string_lossy(), password, 5)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&info).map_err(|err| err.to_string())?
    );
    Ok(ExitCode::SUCCESS)
}

fn build_cli_options(args: &Args) -> Result<Options, String> {
    if let Some(mode) = args.mode.as_deref() {
        let normalized = normalize_mode(Some(mode))?;
        if normalized != "standard" && !PUBLIC_MODE_CHOICES.contains(&normalized) {
            return Err(format!(
                "invalid mode '{mode}' (choose from: {})",
                PUBLIC_MODE_CHOICES.join(", ")
            ));
        }
    }

    build_options(
        args.mode.as_deref(),
        Some(args.ocr.as_str()),
        Some(args.ocr_backend.as_str()),
        args.profile.as_deref(),
        args.content_mode.as_deref(),
        args.export_images,
        args.export_json,
        args.export_chunks,
    )
    .map(|mut options| {
        options.preview_only = args.preview_only;
        options.caps_to_headings = args.caps_to_headings;
        options.defragment_short = args.defragment_short;
        options.heading_size_ratio = args.heading_size_ratio;
        options.orphan_max_len = args.orphan_max_len;
        options.remove_headers_footers = args.remove_headers_footers;
        options.insert_page_breaks = args.insert_page_breaks;
        options
    })
}

fn options_cache_hash(options: &Options) -> Result<String, String> {
    Ok(format!(
        "{}:{}",
        env!("CARGO_PKG_VERSION"),
        options.cache_key()?
    ))
}

fn output_for_single(input_path: &Path, output: Option<&str>) -> PathBuf {
    output
        .map(PathBuf::from)
        .unwrap_or_else(|| input_path.with_extension("md"))
}

fn convert_one(
    input_path: &Path,
    output_path: &Path,
    options: &Options,
    args: &Args,
) -> Result<(), String> {
    if !input_path.exists() {
        return Err(format!("File not found: {}", input_path.display()));
    }
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }

    let cache_dir = default_cache_dir();
    let use_cache = !args.no_cache;
    let needs_side_outputs = options.export_images || options.export_json || options.export_chunks;
    let options_hash = options_cache_hash(options)?;

    if use_cache && !needs_side_outputs {
        if let Some(markdown) = cache_get_markdown(&cache_dir, input_path, Some(&options_hash))? {
            fs::write(output_path, markdown.as_bytes()).map_err(|err| err.to_string())?;
            println!("Cached -> {}", output_path.display());
            return Ok(());
        }
    }

    let markdown = convert_path(
        &input_path.to_string_lossy(),
        &output_path.to_string_lossy(),
        args.password.as_deref(),
        options.clone(),
    )?;

    if use_cache && !needs_side_outputs {
        let _ = cache_store_markdown(
            &cache_dir,
            input_path,
            &markdown,
            Some(&options_hash),
            None,
            DEFAULT_MAX_CACHE_SIZE_MB,
        );
    }

    println!("Saved -> {}", output_path.display());
    Ok(())
}

fn run_batch(
    folder: &Path,
    output: Option<&str>,
    options: &Options,
    args: &Args,
) -> Result<ExitCode, String> {
    let mut pdfs: Vec<PathBuf> = fs::read_dir(folder)
        .map_err(|err| err.to_string())?
        .filter_map(|entry| entry.ok().map(|value| value.path()))
        .filter(|path| {
            path.extension()
                .map(|value| value.to_string_lossy().eq_ignore_ascii_case("pdf"))
                .unwrap_or(false)
        })
        .collect();
    pdfs.sort();

    let output_dir = output
        .map(PathBuf::from)
        .unwrap_or_else(|| folder.to_path_buf());
    fs::create_dir_all(&output_dir).map_err(|err| err.to_string())?;

    let work = || {
        pdfs.par_iter()
            .map(|pdf| {
                let output_path = output_dir.join(
                    pdf.file_stem()
                        .map(|value| format!("{}.md", value.to_string_lossy()))
                        .unwrap_or_else(|| "out.md".to_string()),
                );
                convert_one(pdf, &output_path, options, args)
            })
            .collect::<Vec<_>>()
    };

    let results = if args.workers > 1 {
        rayon::ThreadPoolBuilder::new()
            .num_threads(args.workers)
            .build()
            .map_err(|err| err.to_string())?
            .install(work)
    } else {
        pdfs.iter()
            .map(|pdf| {
                let output_path = output_dir.join(
                    pdf.file_stem()
                        .map(|value| format!("{}.md", value.to_string_lossy()))
                        .unwrap_or_else(|| "out.md".to_string()),
                );
                convert_one(pdf, &output_path, options, args)
            })
            .collect()
    };

    let failed = results.iter().filter(|result| result.is_err()).count();
    for err in results.into_iter().filter_map(Result::err) {
        eprintln!("[ERROR] {err}");
    }

    if failed == 0 {
        Ok(ExitCode::SUCCESS)
    } else {
        Ok(ExitCode::from(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn fixture_path(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("rust")
            .join("vendor")
            .join("mupdf")
            .join("tests")
            .join("files")
            .join(name)
    }

    fn temp_output_dir(prefix: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}_{}_{}", std::process::id(), nonce));
        fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn output_defaults_to_pdf_stem() {
        let path = PathBuf::from("sample.pdf");
        assert_eq!(output_for_single(&path, None), PathBuf::from("sample.md"));
    }

    #[test]
    fn mode_builds_clean_profile() {
        let args = Args {
            input: None,
            output: None,
            batch: false,
            workers: 1,
            no_cache: false,
            ocr: "auto".to_string(),
            ocr_backend: "auto".to_string(),
            mode: Some("clean".to_string()),
            profile: None,
            content_mode: None,
            preview_only: false,
            caps_to_headings: true,
            _no_caps_to_headings: false,
            defragment_short: true,
            _no_defragment_short: false,
            heading_size_ratio: 1.15,
            orphan_max_len: 45,
            remove_headers_footers: true,
            _no_remove_headers_footers: false,
            insert_page_breaks: false,
            export_images: false,
            export_json: false,
            export_chunks: false,
            password: None,
            clear_cache: false,
            setup: false,
            audit: false,
        };
        let options = build_cli_options(&args).expect("options");
        assert_eq!(options.profile, "quality");
        assert_eq!(options.content_mode, "smart");
    }

    #[test]
    fn convert_one_writes_markdown_via_service_runtime() {
        let input = fixture_path("dummy.pdf");
        let dir = temp_output_dir("oximd_cli_smoke");
        let output = dir.join("dummy.md");
        let options = Options::default();
        let args = Args {
            input: Some(input.to_string_lossy().into_owned()),
            output: Some(output.to_string_lossy().into_owned()),
            batch: false,
            workers: 1,
            no_cache: true,
            ocr: "off".to_string(),
            ocr_backend: "auto".to_string(),
            mode: None,
            profile: None,
            content_mode: None,
            preview_only: false,
            caps_to_headings: true,
            _no_caps_to_headings: false,
            defragment_short: true,
            _no_defragment_short: false,
            heading_size_ratio: 1.15,
            orphan_max_len: 45,
            remove_headers_footers: true,
            _no_remove_headers_footers: false,
            insert_page_breaks: false,
            export_images: false,
            export_json: false,
            export_chunks: false,
            password: None,
            clear_cache: false,
            setup: false,
            audit: false,
        };

        convert_one(&input, &output, &options, &args).expect("convert one");
        let markdown = fs::read_to_string(&output).expect("markdown");
        assert!(markdown.contains("Dummy PDF file"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn args_parse_audit_mode() {
        let parsed = Args::try_parse_from(["oximd", "--audit", "dummy.pdf"]).expect("args");
        assert!(parsed.audit);
        assert_eq!(parsed.input.as_deref(), Some("dummy.pdf"));
    }
}
