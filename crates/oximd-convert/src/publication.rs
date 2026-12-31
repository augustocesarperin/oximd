use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use oximd_core::{ConvertRequest, Error};
use tempfile::TempDir;

/// Held while the files are put in place, not while a document is read.
static PUBLISH: Mutex<()> = Mutex::new(());

struct Output {
    staged: PathBuf,
    target: PathBuf,
    backup: PathBuf,
}

#[derive(Default)]
struct Batch {
    dirs: HashMap<PathBuf, TempDir>,
    files: Vec<Output>,
}

impl Batch {
    fn stage(&mut self, input: &Path, target: &Path) -> Result<PathBuf, Error> {
        crate::check_output_path(input, target)?;
        let name = target.file_name().ok_or("Invalid output filename")?;
        let parent = target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let parent = fs::canonicalize(parent)?;
        let target = parent.join(name);
        let dir = match self.dirs.entry(parent) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                let dir = tempfile::Builder::new()
                    .prefix(".oximd-")
                    .tempdir_in(e.key())?;
                fs::create_dir(dir.path().join("new"))?;
                e.insert(dir)
            }
        };
        let staged = dir.path().join("new").join(name);
        if self.files.iter().any(|file| file.target == target) {
            return Err(format!("Duplicate output path: {}", target.display()).into());
        }
        self.files.push(Output {
            target,
            staged: staged.clone(),
            backup: dir.path().join(self.files.len().to_string()),
        });
        Ok(staged)
    }

    fn assets(&mut self, input: &Path) -> Result<Option<PathBuf>, Error> {
        let md = &self.files[0];
        let name = format!(
            "{}_assets",
            md.target.file_stem().unwrap().to_string_lossy()
        );
        let from = md.staged.with_file_name(&name);
        if !from.try_exists()? {
            return Ok(None);
        }
        let to = md.target.with_file_name(name);
        let dir = md.backup.parent().unwrap().to_owned();
        let create = !to.try_exists()?;
        if !create && !fs::symlink_metadata(&to)?.is_dir() {
            return Err(format!("Invalid asset directory: {}", to.display()).into());
        }
        let outputs = self.files.len();
        for item in fs::read_dir(from)? {
            let item = item?;
            let target = to.join(item.file_name());
            crate::check_output_path(input, &target)?;
            if self.files[..outputs]
                .iter()
                .any(|file| file.target == target)
            {
                return Err(format!("Duplicate output path: {}", target.display()).into());
            }
            self.files.push(Output {
                target,
                staged: item.path(),
                backup: dir.join(self.files.len().to_string()),
            });
        }
        if create {
            fs::create_dir(&to)?;
        }
        Ok(create.then_some(to))
    }

    fn first_audit(&self, staged: &ConvertRequest, request: &ConvertRequest) -> Result<(), Error> {
        let (Some(from), Some(to)) = (&staged.paths.output_audit, &request.paths.output_audit)
        else {
            return Ok(());
        };
        if Path::new(from).is_file()
            && self
                .files
                .iter()
                .all(|f| matches!(f.target.try_exists(), Ok(false)))
        {
            fs::rename(from, to)?;
        }
        Ok(())
    }

    fn publish(mut self, created: Option<PathBuf>) -> Result<(), Error> {
        for (i, file) in self.files.iter().enumerate().rev() {
            if let Err(err) = file.install(i != 0) {
                let mut failure = None;
                for previous in &self.files[i + 1..] {
                    if let Err(e) = previous.restore() {
                        failure = Some(e);
                    }
                }
                if let Some(err2) = failure {
                    let backups: Vec<_> = self.dirs.drain().map(|(_, d)| d.keep()).collect();
                    return Err(format!(
                        "{err}; rollback failed: {err2}; saved files: {backups:?}"
                    )
                    .into());
                }
                if let Some(path) = created {
                    let _ = fs::remove_dir(path);
                }
                return Err(io::Error::new(
                    err.kind(),
                    format!("{}: {err}", file.target.display()),
                )
                .into());
            }
        }
        Ok(())
    }
}

impl Output {
    fn install(&self, keep_old: bool) -> io::Result<()> {
        if self.target.try_exists()? {
            let info = fs::symlink_metadata(&self.target)?;
            if !info.is_file() || info.permissions().readonly() {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "not a writable regular file",
                ));
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = info.permissions().mode() & 0o777;
                fs::set_permissions(&self.staged, fs::Permissions::from_mode(mode))?;
            }
            if keep_old && fs::hard_link(&self.target, &self.backup).is_err() {
                fs::copy(&self.target, &self.backup)?;
            }
        }
        fs::rename(&self.staged, &self.target)
    }

    fn restore(&self) -> io::Result<()> {
        if self.backup.try_exists()? {
            fs::rename(&self.backup, &self.target)
        } else {
            fs::remove_file(&self.target)
        }
    }
}

pub(super) fn convert(request: &ConvertRequest) -> Result<String, Error> {
    let mut staged = request.clone();
    let mut batch = Batch::default();
    let input = Path::new(&request.input_pdf);
    staged.options.compare &= crate::has_pages(input);
    let opts = &staged.options;
    let paths = &mut staged.paths;
    paths.output_md = batch
        .stage(input, Path::new(&paths.output_md))?
        .to_string_lossy()
        .into_owned();
    for (enabled, path) in [
        (opts.export_json, &mut paths.output_json),
        (opts.export_chunks, &mut paths.output_chunks),
        (opts.export_audit, &mut paths.output_audit),
        (opts.compare, &mut paths.output_compare),
    ] {
        if let Some(dest) = path.as_mut().filter(|_| enabled) {
            *dest = batch
                .stage(input, Path::new(dest))?
                .to_string_lossy()
                .into_owned();
        }
    }

    let result = crate::pipeline::convert_path(&staged);
    let _lock = PUBLISH.lock().unwrap_or_else(|e| e.into_inner());
    if matches!(result, Err(Error::Conversion(_))) && opts.strict_quality && opts.export_audit {
        batch.first_audit(&staged, request)?;
    }
    let markdown = result?;
    let created = if opts.export_images {
        batch.assets(input)?
    } else {
        None
    };
    batch.publish(created)?;
    Ok(markdown)
}

pub fn write_cached_markdown(input: &Path, output: &Path, markdown: &str) -> Result<(), Error> {
    let mut batch = Batch::default();
    fs::write(batch.stage(input, output)?, markdown)?;
    let _lock = PUBLISH.lock().unwrap_or_else(|e| e.into_inner());
    batch.publish(None)
}
