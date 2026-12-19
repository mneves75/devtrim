//! devtrim: developer-machine disk hygiene.
//!
//! Measure first, classify by risk, and apply only the reviewed plan.

#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        reason = "test assertions fail by panicking"
    )
)]

mod analyze;
pub mod app;
mod app_storage;
mod cli;
mod dashboard;
pub mod engine;
mod explain;
mod free;
mod growth;
pub mod i18n;
mod journal;
mod largest;
mod mcp;
mod ops;
mod process;
#[cfg(test)]
mod properties;
mod report;
mod safety;
mod snapshots;
mod status;
mod suggest;
mod theme;
mod tui;
mod uninstall;
mod volume;
mod worktrees;

#[cfg(fuzzing)]
#[doc(hidden)]
pub mod fuzz_api {
    use std::path::{Path, PathBuf};

    pub fn validate_path_for_deletion(path: &Path, home: &Path) -> bool {
        crate::safety::validate_path_for_deletion(path, home, &[]).is_ok()
    }

    pub fn is_config_protected(path: &Path, protect: &[PathBuf]) -> bool {
        crate::safety::is_config_protected(path, protect)
    }

    pub fn clean(path: &Path) -> PathBuf {
        crate::safety::clean(path)
    }

    pub fn parse_size(value: &str) -> anyhow::Result<u64> {
        crate::ops::docker::parse_size(value)
    }

    pub fn parse_pgrep_pids(output: &[u8], exit_code: Option<i32>) -> anyhow::Result<Vec<u32>> {
        crate::safety::parse_pgrep_pids(output, exit_code)
    }

    pub fn parse_lsof_cwds(output: &[u8], exit_code: Option<i32>) -> anyhow::Result<Vec<PathBuf>> {
        crate::safety::parse_lsof_cwds(output, exit_code)
            .map(|cwds| cwds.paths.into_iter().map(|cwd| cwd.path).collect())
    }

    pub fn parse_lsof_mappings(
        output: &[u8],
        exit_code: Option<i32>,
    ) -> anyhow::Result<Vec<(u64, PathBuf)>> {
        crate::safety::parse_lsof_mappings(output, exit_code).map(|mappings| {
            mappings
                .into_iter()
                .map(|mapping| (mapping.dev, mapping.path))
                .collect()
        })
    }

    pub fn parse_lsof_open_files(
        output: &[u8],
        exit_code: Option<i32>,
    ) -> anyhow::Result<Vec<(u64, PathBuf)>> {
        crate::safety::parse_lsof_open_files(output, exit_code).map(|files| {
            files
                .into_iter()
                .map(|file| (file.dev, file.path))
                .collect()
        })
    }

    pub fn decode_lsof_name(name: &[u8]) -> anyhow::Result<Vec<u8>> {
        crate::safety::decode_lsof_name(name)
    }

    /// The `~/Library` subtrees outside `Caches` the protection boundary carves out.
    pub fn managed_library_subpaths() -> &'static [&'static str] {
        crate::safety::MANAGED_LIBRARY_SUBPATHS
    }

    /// The `~/Library/Caches` children the protection boundary carves out.
    pub fn managed_library_caches() -> Vec<&'static str> {
        crate::safety::MANAGED_LIBRARY_CACHES
            .iter()
            .map(|entry| entry.relative)
            .collect()
    }

    pub fn codex_version_core(version: &str) -> Option<[u64; 3]> {
        crate::ops::agents::codex_version_core(version)
    }

    pub fn parse_config_str(input: &str) -> anyhow::Result<()> {
        crate::safety::parse_config_str(input).map(|_| ())
    }

    pub fn parse_porcelain_status(output: &[u8]) -> anyhow::Result<usize> {
        crate::ops::project::parse_porcelain_status_count(output)
    }
}
