use anyhow::{Context, Result};
use std::{path::Path, process::Command};

pub fn open_directory(terminal_cmd: &str, dir: &Path) -> Result<()> {
    let bin = terminal_cmd.trim();
    let bin = if bin.is_empty() { "kitty" } else { bin };
    let mut cmd = Command::new(bin);
    if bin.ends_with("kitty") {
        cmd.arg("--directory").arg(dir);
    } else {
        cmd.current_dir(dir);
    }
    cmd.spawn()
        .with_context(|| format!("failed to launch terminal '{bin}' in {}", dir.display()))?;
    Ok(())
}

pub fn open_with_shell_command(terminal_cmd: &str, dir: &Path, shell_cmd: &str) -> Result<()> {
    let bin = terminal_cmd.trim();
    let bin = if bin.is_empty() { "kitty" } else { bin };
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    let wrapped = format!("{shell_cmd}; exec {shell}");

    let mut cmd = Command::new(bin);
    if bin.ends_with("kitty") {
        cmd.arg("--directory")
            .arg(dir)
            .arg("sh")
            .arg("-lc")
            .arg(&wrapped);
    } else {
        cmd.current_dir(dir).arg("-e").arg("sh").arg("-lc").arg(&wrapped);
    }
    cmd.spawn()
        .with_context(|| format!("failed to launch '{bin}' for command in {}", dir.display()))?;
    Ok(())
}
