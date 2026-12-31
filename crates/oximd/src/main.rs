mod args;
mod convert;
mod mcp;

use std::fmt::Display;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use oximd_convert::{
    Error, OcrBackendStatus, cache_clear_all, default_cache_dir, inspect_path, ocr_backends,
};
use oximd_core::listen_to_progress;
use oximd_search::{Guide, Library, Pictures};
use serde::Serialize;
use tempfile::NamedTempFile;

use args::{Args, build_cli_options};
use convert::{convert_one, documents_in, output_for_single, print_markdown, run_batch};

#[global_allocator]
static GLOBAL_ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

const STANDARD_STREAM: &str = "-";
const GUIDE: Guide = Guide {
    to_read: "Read one: its document with --read \"line N\".",
    to_convert: "--batch --export-images --mark-pages on their folder writes it.",
};

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("[ERROR] {err}");
            ExitCode::from(1)
        }
    }
}

fn mcp_entry(program: Option<&Path>) -> serde_json::Value {
    let command = program
        .and_then(Path::to_str)
        .unwrap_or(env!("CARGO_PKG_NAME"));
    serde_json::json!({ "oximd": { "command": command, "args": ["--mcp"] } })
}

fn print_line(line: impl Display) -> io::Result<()> {
    match writeln!(io::stdout(), "{line}") {
        Err(err) if err.kind() != io::ErrorKind::BrokenPipe => Err(err),
        _ => Ok(()),
    }
}

fn run() -> Result<ExitCode, String> {
    let args = Args::parse();
    if args.verbose {
        oximd_core::show_phase_timings();
    }

    let setup_command = args.input.as_deref() == Some("setup") && !Path::new("setup").exists();
    if args.setup || setup_command {
        let entry = mcp_entry(std::env::current_exe().ok().as_deref());
        print_line(format_args!("{entry:#}")).map_err(|err| err.to_string())?;
        return Ok(ExitCode::SUCCESS);
    }
    if args.mcp {
        mcp::run(args.input.map(PathBuf::from)).map_err(|err| err.to_string())?;
        return Ok(ExitCode::SUCCESS);
    }
    if args.clear_cache {
        let cache_dir = default_cache_dir();
        cache_clear_all(&cache_dir).map_err(|err| err.to_string())?;
        print_line(format_args!("Cleared cache at {}", cache_dir.display()))
            .map_err(|err| err.to_string())?;
        return Ok(ExitCode::SUCCESS);
    }
    if args.ocr_doctor {
        print_line(ocr_doctor_report(&ocr_backends())).map_err(|err| err.to_string())?;
        return Ok(ExitCode::SUCCESS);
    }

    let name = args
        .input
        .as_deref()
        .ok_or("input file or folder is required")?;
    let piped = match name {
        STANDARD_STREAM => Some(saved_standard_input().map_err(|err| err.to_string())?),
        _ => None,
    };
    let input = piped.as_ref().map_or(Path::new(name), NamedTempFile::path);
    let answer = ask(input, &args).map_err(|err| error_line(input, &err))?;
    if let Some(code) = answer {
        return Ok(code);
    }
    if input.is_dir() && !args.batch {
        return Err(format!(
            "{name} is a folder: add --batch to convert every document in it"
        ));
    }
    if !args.batch && io::stderr().is_terminal() {
        listen_to_progress(show_progress);
    }
    let options = build_cli_options(&args);
    let output = args.output.as_deref();
    if args.audit {
        return print_audits(input, args.batch, args.password.as_deref());
    }
    if output == Some(STANDARD_STREAM) || piped.is_some() && output.is_none() {
        print_markdown(input, options, &args)?;
        return Ok(ExitCode::SUCCESS);
    }
    if args.batch {
        return run_batch(input, output, &options, &args);
    }
    let output = output_for_single(input, output);
    convert_one(input, &output, &options, &args, &default_cache_dir())
        .map_err(|err| error_line(input, &err))?;
    Ok(ExitCode::SUCCESS)
}

fn show_progress(done: usize, all: usize) {
    if done < all {
        eprint!("\rRead {done} of {all} pictures");
    } else {
        eprint!("\r{:40}\r", "");
    }
}

fn saved_standard_input() -> io::Result<NamedTempFile> {
    let mut file = NamedTempFile::new()?;
    io::copy(&mut io::stdin().lock(), &mut file)?;
    Ok(file)
}

fn ask(input: &Path, args: &Args) -> Result<Option<ExitCode>, Error> {
    let library = Library::new(None);
    let mut code = ExitCode::SUCCESS;
    let answer = if let Some(words) = &args.search {
        library.find(input, words, args.limit, GUIDE)?
    } else if let Some(place) = &args.read {
        library.read(input, place, Pictures::Named)?.text
    } else if let Some(quote) = &args.quote {
        let verdict = library.check(input, quote, GUIDE)?;
        if !verdict.is_word_for_word {
            code = ExitCode::FAILURE;
        }
        verdict.text
    } else if let Some(skill) = &args.skill {
        library.write_skill(input, &from_home(skill), &command(), GUIDE)?
    } else {
        return Ok(None);
    };
    print_line(answer)?;
    Ok(Some(code))
}

fn from_home(path: &Path) -> PathBuf {
    let home = std::env::home_dir();
    match (path.strip_prefix("~"), home) {
        (Ok(rest), Some(home)) => home.join(rest),
        _ => path.to_path_buf(),
    }
}

fn command() -> String {
    let name = env!("CARGO_PKG_NAME");
    let Ok(place) = std::env::current_exe() else {
        return name.to_owned();
    };
    let folders = std::env::var_os("PATH").unwrap_or_default();
    let known = std::env::split_paths(&folders)
        .map(|folder| folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
        .find(|file| file.is_file());
    let is_this = |file: PathBuf| file.canonicalize().ok() == place.canonicalize().ok();
    if known.is_some_and(is_this) {
        return name.to_owned();
    }
    let mut place = place.to_string_lossy().into_owned();
    if cfg!(windows) {
        place = place.replace('\\', "/");
    }
    if place.contains(' ') {
        format!("\"{place}\"")
    } else {
        place
    }
}

fn print_audits(input: &Path, batch: bool, password: Option<&str>) -> Result<ExitCode, String> {
    let audit = |path: &Path| {
        inspect_path(&path.to_string_lossy(), password).map_err(|err| error_line(path, &err))
    };
    if !batch {
        print_json(&audit(input)?)?;
        return Ok(ExitCode::SUCCESS);
    }
    let mut reports = Vec::new();
    let mut code = ExitCode::SUCCESS;
    let is_pdf = |path: &Path| {
        path.extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
    };
    for path in documents_in(input, is_pdf)? {
        match audit(&path) {
            Ok(report) => reports.push(report),
            Err(message) => {
                eprintln!("[ERROR] {message}");
                code = ExitCode::FAILURE;
            }
        }
    }
    print_json(&reports)?;
    Ok(code)
}

fn print_json(value: &impl Serialize) -> Result<(), String> {
    let json = serde_json::to_string_pretty(value).map_err(|err| err.to_string())?;
    print_line(json).map_err(|err| err.to_string())
}

fn ocr_doctor_report(backends: &[OcrBackendStatus]) -> String {
    let mut lines = Vec::new();
    for backend in backends {
        let state = if backend.available {
            "available"
        } else {
            "unavailable"
        };
        lines.push(format!("{}: {state}", backend.name));
        lines.push(format!("  {}", backend.detail));
        if !backend.languages.is_empty() {
            lines.push(format!("  languages: {}", backend.languages.join(", ")));
        }
    }
    lines.join("\n")
}

fn error_line(path: &Path, err: &Error) -> String {
    format!("[{}] {}: {err}", err.kind(), path.display())
}

#[cfg(test)]
mod tests;
