use anyhow::{Context, Result};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub fn default_db_path() -> Result<PathBuf> {
    if let Some(override_path) = std::env::var_os("AUTOMATOR_DB_PATH") {
        return Ok(PathBuf::from(override_path));
    }
    let data_dir = dirs::data_local_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join(".local/share")))
        .context("could not determine local data directory")?;
    let dir = data_dir.join("automator");
    fs::create_dir_all(&dir)?;
    Ok(dir.join("automator.db"))
}

pub fn logs_dir() -> Result<PathBuf> {
    let base = default_db_path()?
        .parent()
        .map(Path::to_path_buf)
        .context("db path has no parent")?;
    let dir = base.join("logs");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn run_log_path(run_id: &str) -> Result<PathBuf> {
    Ok(logs_dir()?.join(format!("{run_id}.log")))
}

pub fn run_prompt_path(run_id: &str) -> Result<PathBuf> {
    Ok(logs_dir()?.join(format!("{run_id}.prompt.md")))
}

pub fn expand_path(raw: &str) -> PathBuf {
    let expanded = shellexpand::tilde(raw);
    PathBuf::from(expanded.as_ref())
}

/// Converts a display name or raw slug into a safe lowercase path component.
pub fn slugify(input: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in input.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '.' || ch == '_' {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() || out == "." || out == ".." {
        "item".into()
    } else {
        out
    }
}

pub fn is_safe_component(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && !s.contains('/')
        && !s.contains('\\')
        && !s.contains('\0')
}

/// Resolves the model-first benchmark directory:
/// `<root>/<model-slug>/<test-slug>` or `<root>/<model-slug>/<test-slug>-v2`, `-v3`, ...
///
/// The model folder itself is NEVER auto-suffixed; only the benchmark/test folder inside it is.
pub fn next_benchmark_dir(
    root: &Path,
    model_slug: &str,
    test_slug: &str,
) -> Result<(String, PathBuf)> {
    let model_clean = slugify(model_slug);
    let test_clean = slugify(test_slug);
    if !is_safe_component(&model_clean) || !is_safe_component(&test_clean) {
        anyhow::bail!("unsafe path component: model={model_clean}, test={test_clean}");
    }
    let model_dir = root.join(&model_clean);
    let first = model_dir.join(&test_clean);
    if !first.exists() {
        return Ok((test_clean, first));
    }
    for n in 2.. {
        let resolved_slug = format!("{test_clean}-v{n}");
        let candidate = model_dir.join(&resolved_slug);
        if !candidate.exists() {
            return Ok((resolved_slug, candidate));
        }
    }
    unreachable!()
}

/// Atomically creates and returns the next available model-first benchmark directory.
/// Safe to call concurrently for the same `(model_slug, test_slug)`.
pub fn reserve_benchmark_dir(
    root: &Path,
    model_slug: &str,
    test_slug: &str,
) -> Result<(String, PathBuf)> {
    let model_clean = slugify(model_slug);
    let test_clean = slugify(test_slug);
    if !is_safe_component(&model_clean) || !is_safe_component(&test_clean) {
        anyhow::bail!("unsafe path component: model={model_clean}, test={test_clean}");
    }
    let model_dir = root.join(&model_clean);
    fs::create_dir_all(&model_dir)?;

    let first = model_dir.join(&test_clean);
    match fs::create_dir(&first) {
        Ok(()) => return Ok((test_clean, first)),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    for n in 2.. {
        let resolved_slug = format!("{test_clean}-v{n}");
        let candidate = model_dir.join(&resolved_slug);
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok((resolved_slug, candidate)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    unreachable!()
}

pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_folder_never_suffixes_only_test_slug_does() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();

        let (slug1, dir1) = next_benchmark_dir(root, "Opus 5.5", "web-arabic").unwrap();
        assert_eq!(slug1, "web-arabic");
        assert_eq!(dir1, root.join("opus-5.5").join("web-arabic"));
        fs::create_dir_all(&dir1).unwrap();

        let (slug2, dir2) = next_benchmark_dir(root, "Opus 5.5", "web-arabic").unwrap();
        assert_eq!(slug2, "web-arabic-v2");
        assert_eq!(dir2, root.join("opus-5.5").join("web-arabic-v2"));
        fs::create_dir_all(&dir2).unwrap();

        let (slug3, dir3) = next_benchmark_dir(root, "Opus 5.5", "web-arabic").unwrap();
        assert_eq!(slug3, "web-arabic-v3");
        assert_eq!(dir3, root.join("opus-5.5").join("web-arabic-v3"));
    }

    #[test]
    fn reserve_benchmark_dir_allocates_unique_dirs_concurrently() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_path_buf();

        let handles: Vec<_> = (0..4)
            .map(|_| {
                let r = root.clone();
                std::thread::spawn(move || {
                    reserve_benchmark_dir(&r, "Opus 5.6", "web-design-5").unwrap()
                })
            })
            .collect();

        let mut slugs: Vec<String> = handles
            .into_iter()
            .map(|h| h.join().unwrap().0)
            .collect();
        slugs.sort();
        assert_eq!(
            slugs,
            vec![
                "web-design-5",
                "web-design-5-v2",
                "web-design-5-v3",
                "web-design-5-v4",
            ]
        );
    }

    #[test]
    fn slugify_handles_unicode_and_spaces() {
        assert_eq!(slugify("GPT-6.2 Astra"), "gpt-6.2-astra");
        assert_eq!(slugify("  web 5 designs! "), "web-5-designs");
        assert_eq!(slugify("اختبار"), "item");
    }
}
