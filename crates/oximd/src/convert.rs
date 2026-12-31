use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use oximd_convert::{
    Error, build_fingerprint, cache_get_markdown, cache_key, cache_store_markdown, convert_path,
    default_cache_dir, files_below, has_pages, is_document, markdown_output_paths, read_path,
};
use oximd_core::Options;
use rayon::prelude::*;

use crate::args::Args;
use crate::{error_line, print_line};

pub(super) fn convert_one(
    input_path: &Path,
    output_path: &Path,
    options: &Options,
    args: &Args,
    cache_dir: &Path,
) -> Result<(), Error> {
    let timer = StageTimer::new(input_path);
    if !input_path.exists() {
        return Err(Error::NotFound(input_path.to_path_buf()));
    }
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let started = Instant::now();
    let cache_key = cache_allowed(input_path, args, options)
        .then(|| options_cache_hash(options, build_fingerprint()))
        .flatten()
        .and_then(|hash| cache_key(input_path, &hash).ok());
    if let Some(key) = &cache_key {
        let cached = cache_get_markdown(cache_dir, key);
        timer.log(
            if cached.is_some() {
                "cache_lookup_hit"
            } else {
                "cache_lookup_miss"
            },
            started,
        );
        if let Some(markdown) = cached {
            oximd_convert::write_cached_markdown(input_path, output_path, &markdown)?;
            timer.log_total();
            print_line(format_args!("Cached -> {}", output_path.display()))?;
            warn_of_missing_text(input_path, &markdown);
            return Ok(());
        }
    }

    let started = Instant::now();
    let markdown = convert_path(
        &input_path.to_string_lossy(),
        &output_path.to_string_lossy(),
        args.password.as_deref(),
        options.clone(),
    )?;
    timer.log("convert_path", started);

    if let Some(key) = &cache_key {
        let started = Instant::now();
        if let Err(err) = cache_store_markdown(cache_dir, key, &markdown) {
            eprintln!(
                "[WARN] cache store failed for {}: {err}",
                input_path.display()
            );
        }
        timer.log("cache_store", started);
    }

    timer.log_total();
    print_line(format_args!("Saved -> {}", output_path.display()))?;
    if options.compare && has_pages(input_path) {
        let page = output_path.with_extension("compare.html");
        print_line(format_args!("Compare -> {}", page.display()))?;
    } else if options.compare {
        eprintln!(
            "[WARNING] {}: only a PDF or a picture has pages to compare",
            input_path.display()
        );
    }
    warn_of_missing_text(input_path, &markdown);
    Ok(())
}

pub(super) fn print_markdown(input: &Path, options: Options, args: &Args) -> Result<(), String> {
    if args.batch || writes_other_files(&options) {
        return Err("only the Markdown of one document can be printed: name a file with -o".into());
    }
    let markdown = read_path(&input.to_string_lossy(), args.password.as_deref(), options)
        .map_err(|err| error_line(input, &err))?;
    print_line(&markdown).map_err(|err| err.to_string())?;
    warn_of_missing_text(input, &markdown);
    Ok(())
}

fn warn_of_missing_text(input: &Path, markdown: &str) {
    let mut notices = markdown
        .split("\n\n")
        .take_while(|part| part.starts_with("> "));
    let missing = notices.find_map(|notice| {
        notice
            .strip_prefix("> OxiMD: ")
            .or_else(|| notice.strip_prefix("> [!WARNING]\n> "))
    });
    if let Some(missing) = missing {
        eprintln!("[WARNING] {}: {missing}", input.display());
    }
}

pub(super) fn output_for_single(input_path: &Path, output: Option<&str>) -> PathBuf {
    output.map_or_else(|| input_path.with_extension("md"), PathBuf::from)
}

pub(super) fn options_cache_hash(options: &Options, build: Option<&str>) -> Option<String> {
    Some(format!("{}:{}", build?, options.cache_key().ok()?))
}

pub(super) fn cache_allowed(input: &Path, args: &Args, options: &Options) -> bool {
    let protected = args
        .password
        .as_deref()
        .is_some_and(|password| !password.is_empty());
    let external_ocr = oximd_convert::uses_external_reader(options);
    if args.no_cache || writes_other_files(options) || protected || external_ocr {
        return false;
    }
    !options.ocr_mode.reads_pictures()
        || !oximd_convert::file_looks_like_html(&input.to_string_lossy())
}

fn writes_other_files(options: &Options) -> bool {
    options.export_images
        || options.export_json
        || options.export_chunks
        || options.export_audit
        || options.compare
}

pub(super) fn run_batch(
    folder: &Path,
    output: Option<&str>,
    options: &Options,
    args: &Args,
) -> Result<ExitCode, String> {
    let inputs = documents_in(folder, is_document)?;
    let output_dir = output.map_or(folder, Path::new);
    fs::create_dir_all(output_dir).map_err(|err| err.to_string())?;
    let mut jobs: Vec<(&PathBuf, PathBuf)> = Vec::with_capacity(inputs.len());
    for together in inputs.chunk_by(|left, right| left.parent() == right.parent()) {
        let parent = together[0].parent().unwrap_or(folder);
        let output_dir = output_dir.join(parent.strip_prefix(folder).unwrap_or(parent));
        let outputs = markdown_output_paths(together, Some(&output_dir));
        jobs.extend(together.iter().zip(outputs));
    }

    let convert = |(input, output): &(&PathBuf, PathBuf)| {
        convert_one(input, output, options, args, &default_cache_dir())
            .err()
            .map(|err| (input.to_path_buf(), err))
    };
    let failures: Vec<(PathBuf, Error)> = if args.workers > 1 {
        rayon::ThreadPoolBuilder::new()
            .num_threads(args.workers)
            .build()
            .map_err(|err| err.to_string())?
            .install(|| jobs.par_iter().filter_map(convert).collect())
    } else {
        jobs.iter().filter_map(convert).collect()
    };

    for (input, err) in &failures {
        eprintln!("[ERROR] {}", error_line(input, err));
    }
    if let Some(summary) = failure_summary(inputs.len(), &failures) {
        eprintln!("{summary}");
    }
    Ok(if failures.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

pub(super) fn documents_in(
    folder: &Path,
    is_wanted: fn(&Path) -> bool,
) -> Result<Vec<PathBuf>, String> {
    if !folder.is_dir() {
        return Err("batch mode requires a folder input".to_string());
    }
    let mut documents: Vec<PathBuf> = files_below(folder)
        .map_err(|err| err.to_string())?
        .iter()
        .map(fs::DirEntry::path)
        .filter(|path| is_wanted(path) && path.is_file())
        .collect();
    documents.sort_by(|left, right| (left.parent(), left).cmp(&(right.parent(), right)));
    if documents.is_empty() {
        eprintln!("[WARNING] no document in {}", folder.display());
    }
    Ok(documents)
}

pub(super) fn failure_summary(total: usize, failures: &[(PathBuf, Error)]) -> Option<String> {
    if failures.is_empty() {
        return None;
    }
    let mut counts = BTreeMap::<&str, usize>::new();
    for (_, err) in failures {
        *counts.entry(err.kind()).or_default() += 1;
    }
    let mut ordered: Vec<(&str, usize)> = counts.into_iter().collect();
    ordered.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(right.0)));
    let kinds = ordered
        .into_iter()
        .map(|(kind, count)| format!("{kind}={count}"))
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!(
        "[SUMMARY] total={total} ok={} failed={} kinds: {kinds}",
        total.saturating_sub(failures.len()),
        failures.len()
    ))
}

struct StageTimer<'a> {
    input: &'a Path,
    started: Instant,
    enabled: bool,
}

impl<'a> StageTimer<'a> {
    fn new(input: &'a Path) -> Self {
        Self {
            input,
            started: Instant::now(),
            enabled: oximd_core::phase_timings_are_shown(),
        }
    }

    fn log(&self, stage: &str, started: Instant) {
        if self.enabled {
            eprintln!(
                "[TIMING] {} stage={stage} ms={}",
                self.input.display(),
                started.elapsed().as_millis()
            );
        }
    }

    fn log_total(&self) {
        self.log("total", self.started);
    }
}
