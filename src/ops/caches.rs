//! Regenerable download caches. Filesystem targets remain Trash-first.

use anyhow::{Context, Result};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::project::{UnreadFolder, error_finding, has_git_marker, unread_folders_finding};
use super::{
    Action, ApplyOutcome, Finding, Op, apply_filesystem_finding, apply_uv_cache_finding,
    dir_measure, removal_note,
};
use crate::process::{BoundedCommand as _, PROBE_TIMEOUT, QUERY_TIMEOUT};
use crate::report::TargetAuthority;
use crate::safety::{Ctx, DeletionEntry, Size, escalate};

pub(crate) struct Caches;

const UV_CACHE: &str = ".cache/uv";

/// Exact paths relative to `$HOME`, each owned by one tool that re-creates it.
///
/// These are the tools that keep their cache outside `~/Library/Caches` on
/// macOS. A tool that uses the platform location is listed once, in
/// [`crate::safety::MANAGED_LIBRARY_CACHES`], rather than twice under two
/// spellings — two findings sharing one label would read as a duplicate rather
/// than as two places.
const CACHES: &[DeletionEntry] = &[
    DeletionEntry {
        label: "huggingface model cache",
        relative: ".cache/huggingface/hub",
        evidence: "Model snapshots re-downloaded on next use. Scoped to `hub` \
                   so the sibling tokens and settings are never authority.",
    },
    DeletionEntry {
        label: "uv package cache",
        relative: UV_CACHE,
        evidence: "uv documents `$HOME/.cache/uv` as its Unix cache and \
                   `uv cache clean` as removing every entry; uv refills it on \
                   the next resolve. Apply takes uv's own cache lock first, \
                   as `uv cache clean` does. uv writes an empty `.git` into \
                   its `sdists-v<N>` bucket (uv 0.9.24 \
                   `crates/uv-cache/src/lib.rs:439-449`), which the sink \
                   tolerates in exactly that shape.",
    },
    DeletionEntry {
        label: "Corepack package-manager cache",
        relative: ".cache/node/corepack",
        evidence: "Corepack's README (nodejs/corepack d4dcb1f, v0.36.0): \
                   `COREPACK_HOME` is where Corepack installs the package \
                   managers it downloads and defaults to \
                   `$HOME/.cache/node/corepack` outside Windows; `corepack \
                   cache clean` clears it. Only this child is listed: Node \
                   itself documents nothing under `~/.cache/node` (its compile \
                   cache defaults to the system temporary directory), so the \
                   parent has no owner to vouch for it.",
    },
    DeletionEntry {
        label: "bun package cache",
        relative: ".bun/install/cache",
        evidence: "Bun's documented global install cache; `bun pm cache rm` is \
                   the vendor equivalent. Existing `node_modules` are untouched.",
    },
    DeletionEntry {
        label: "GitHub CLI cache",
        relative: ".cache/gh",
        evidence: "go-gh resolves the CLI cache to `$XDG_CACHE_HOME/gh`, then \
                   `~/.cache/gh`; never `~/Library/Caches` on macOS. Verified \
                   present here with `XDG_CACHE_HOME` unset. Holds API \
                   responses and the sigstore trust cache, both re-fetched. \
                   Credentials live in `~/.config/gh/hosts.yml` or the keychain, \
                   never here — though cached private API bodies can.",
    },
    DeletionEntry {
        label: "cargo registry download cache",
        relative: ".cargo/registry/cache",
        evidence: "Cargo's own guide states any part of this cache may be \
                   removed and Cargo restores sources by re-downloading.",
    },
    DeletionEntry {
        label: "cargo registry sources",
        relative: ".cargo/registry/src",
        evidence: "Unpacked form of the `.crate` archives above; Cargo \
                   re-extracts or re-downloads it, which is why Cargo's own CI \
                   guidance excludes it from caching.",
    },
    DeletionEntry {
        label: "Poetry HTTP metadata cache",
        relative: "Library/Caches/pypoetry/cache",
        evidence: "Poetry configuration documentation \
                   (python-poetry.org/docs/configuration/#cache-dir): `cache` \
                   stores regenerable repository metadata cleared by `poetry \
                   cache clear`; sibling `virtualenvs` stays protected.",
    },
    DeletionEntry {
        label: "Poetry downloaded artifacts cache",
        relative: "Library/Caches/pypoetry/artifacts",
        evidence: "Poetry configuration documentation \
                   (python-poetry.org/docs/configuration/#cache-dir): `artifacts` \
                   stores downloaded wheels and sdists cleared by `poetry cache \
                   clear`; sibling `virtualenvs` stays protected.",
    },
];

const _: () = assert!(
    crate::safety::evidence_is_present(CACHES),
    "every built-in cache needs evidence for why it may be deleted"
);

/// The two children of Gradle's user home that are caches, relative to that
/// home. Never the home itself, which holds `gradle.properties` and `init.d`.
const GRADLE: &[DeletionEntry] = &[
    DeletionEntry {
        label: "Gradle caches",
        relative: "caches",
        evidence: "Gradle 9.8.1 \"Gradle User Home and Cache Cleanup\" \
                   (docs.gradle.org/current/userguide/directory_layout.html): \
                   version-specific caches \"are recreated on first use of that \
                   Gradle version\", and Gradle itself deletes them after 30 \
                   days unused and shared-cache files after 7 or 30; a \
                   dependency missing from the cache is downloaded again \
                   (dependency_caching.html). Source-dependency checkouts \
                   (`vcs-1`) are build-tree scoped, never here (gradle/gradle \
                   4c8b4c5 `VersionControlRepositoryCacheFactory`). Refused \
                   while any Gradle process runs.",
    },
    DeletionEntry {
        label: "Gradle wrapper distributions",
        relative: "wrapper/dists",
        evidence: "Same page: \"Distributions downloaded by the Gradle \
                   Wrapper\", which Gradle's own cleanup deletes once unused; \
                   the Wrapper downloads a missing distribution again before it \
                   runs (gradle_wrapper.html, 9.8.1). Refused while any Gradle \
                   process runs, since one may be executing from it.",
    },
];

const _: () = assert!(
    crate::safety::evidence_is_present(GRADLE),
    "every Gradle cache needs evidence for why it may be deleted"
);

/// The `~/Library/Caches` half of the same list, derived from the closed
/// carve-out in the protection boundary so a cache can never be previewed
/// without also being deletable, or protected without also being unlisted.
/// pnpm's cache is offered as its metadata folders instead
/// ([`pnpm_metadata_findings`]), so it is never a whole-folder target.
fn library_caches(home: &Path) -> impl Iterator<Item = (&'static str, PathBuf)> {
    crate::safety::MANAGED_LIBRARY_CACHES
        .iter()
        .filter(|entry| entry.relative != crate::safety::PNPM_CACHE)
        .map(|entry| {
            (
                entry.label,
                home.join("Library/Caches").join(entry.relative),
            )
        })
}

#[derive(Default)]
struct CacheBranchOutput {
    findings: Vec<Finding>,
    unread: Vec<UnreadFolder>,
    diagnostics: Vec<(&'static str, String)>,
}

fn join_branch<T>(handle: std::thread::ScopedJoinHandle<'_, T>, label: &str) -> Result<T> {
    handle
        .join()
        .map_err(|_| anyhow::anyhow!("{label} cache scan thread panicked"))
}

fn measure_static_caches(home: &Path) -> Result<(Vec<Finding>, Vec<UnreadFolder>)> {
    let entries: Vec<(&'static str, PathBuf)> = CACHES
        .iter()
        .map(|entry| (entry.label, home.join(entry.relative)))
        .chain(library_caches(home))
        .collect();
    let measured_entries = super::project::map_indexed_parallel(&entries, |(label, path)| {
        let mut unread = Vec::new();
        let size = measured(path, &mut unread);
        let finding = (size.allocated > 0).then(|| cache_finding(label, path.clone(), size, 3));
        (finding, unread)
    })?;
    let mut findings = Vec::new();
    let mut unread = Vec::new();
    for (finding, mut entry_unread) in measured_entries {
        if let Some(finding) = finding {
            findings.push(finding);
        }
        unread.append(&mut entry_unread);
    }
    Ok((findings, unread))
}

fn scan_pnpm_branch(home: &Path) -> CacheBranchOutput {
    let mut output = CacheBranchOutput::default();
    match pnpm_metadata_findings(home, &mut output.unread) {
        Ok(pnpm) => output.findings.extend(pnpm),
        Err(error) => output
            .unread
            .push(UnreadFolder::new(&pnpm_cache(home), &error)),
    }
    output
}

fn scan_npm_branch(ctx: &Ctx) -> (Option<PathBuf>, CacheBranchOutput) {
    let mut output = CacheBranchOutput::default();
    let npm_root = npm_reported_root(ctx);
    let npm_reported = npm_root.as_ref().ok().cloned().flatten();
    match npm_root.map(|root| {
        root.and_then(|root| {
            eligible_owner_root_into("npm", root, &ctx.home, &mut output.diagnostics)
        })
    }) {
        Ok(Some(path)) => {
            let store = path.join(NPM_STORE);
            let size = measured(&store, &mut output.unread);
            if size.allocated > 0 {
                let mut finding = cache_finding("npm package cache", store, size, 2)
                    .with_authority(TargetAuthority::NpmCacheStore);
                finding.note = "what `npm cache clean --force` removes: packages download \
                                again on next install; npx installs (`_npx`) stay, since a \
                                running npx tool loads them"
                    .to_string();
                output.findings.push(finding);
            }
        }
        Ok(None) => {}
        Err(error) => output.findings.push(not_judged("npm cache folder", &error)),
    }
    (npm_reported, output)
}

fn scan_brew_branch(ctx: &Ctx) -> CacheBranchOutput {
    let mut output = CacheBranchOutput::default();
    let brew_root = command_path("brew", &["--cache"], &ctx.home, &[])
        .and_then(|path| {
            path.map(|path| resolved_owner_path("brew", path))
                .transpose()
        })
        .map(|path| {
            path.and_then(|path| {
                eligible_owner_root_into("brew", path, &ctx.home, &mut output.diagnostics)
            })
        });
    match brew_root {
        Ok(Some(path)) => match brew_cache_findings(&path, &ctx.home, &mut output.unread) {
            Ok(brew) => output.findings.extend(brew),
            Err(error) => output.unread.push(UnreadFolder::new(&path, &error)),
        },
        Ok(None) => {}
        Err(error) => output.findings.push(not_judged("Homebrew cache", &error)),
    }
    output
}

fn scan_gradle_branch(home: &Path) -> (Result<Option<PathBuf>>, CacheBranchOutput) {
    let mut output = CacheBranchOutput::default();
    let gradle_home = gradle_user_home(home);
    output.findings = gradle_findings(
        home,
        gradle_home.as_ref(),
        &mut output.unread,
        &mut output.diagnostics,
    );
    (gradle_home, output)
}

fn scan_go_branch(ctx: &Ctx) -> CacheBranchOutput {
    let mut output = CacheBranchOutput::default();
    match go_module_cache(ctx, Some(&mut output.diagnostics)) {
        Ok(Some(path)) => {
            let size = measured(&path, &mut output.unread);
            if size.allocated > 0 {
                let mut finding = cache_finding("Go module cache", path, size, 3);
                finding.note = "Go downloads modules again on next build; moved to the Trash, \
                                `devtrim trash-empty` frees it; Go keeps the cache read-only, \
                                so permanent removal in place is refused (`go clean -modcache` \
                                is Go's own way)"
                    .to_string();
                output.findings.push(finding);
            }
        }
        Ok(None) => {}
        Err(error) => output.findings.push(not_judged("Go module cache", &error)),
    }
    output
}

impl Op for Caches {
    fn name(&self) -> &'static str {
        "caches"
    }

    fn scan(
        &self,
        ctx: &Ctx,
        _observations: &super::project::ScanObservations,
    ) -> Result<Vec<Finding>> {
        // A cache whose size cannot be measured offers nothing and is named in
        // one error finding (S8): it must not stop the caches listed after it.
        // An owner command that fails withholds only its own cache; the caches
        // listed after it are still judged, against npm's default folders alone.
        let (
            static_result,
            pnpm_branch,
            npm_result,
            brew_branch,
            gradle_branch,
            go_branch,
            obsolete_branch,
        ) = std::thread::scope(|scope| {
            let pnpm_handle = scope.spawn(|| scan_pnpm_branch(&ctx.home));
            let npm_handle = scope.spawn(|| scan_npm_branch(ctx));
            let brew_handle = scope.spawn(|| scan_brew_branch(ctx));
            let gradle_handle = scope.spawn(|| scan_gradle_branch(&ctx.home));
            let go_handle = scope.spawn(|| scan_go_branch(ctx));
            let obsolete_handle = scope.spawn(|| scan_obsolete_extensions_branch(&ctx.home));
            let static_result = measure_static_caches(&ctx.home);
            (
                static_result,
                join_branch(pnpm_handle, "pnpm"),
                join_branch(npm_handle, "npm"),
                join_branch(brew_handle, "brew"),
                join_branch(gradle_handle, "gradle"),
                join_branch(go_handle, "go"),
                join_branch(obsolete_handle, "obsolete extensions"),
            )
        });
        let (mut other_findings, mut unread) = static_result?;
        let (npm_reported, mut npm_branch) = npm_result?;
        let mut pnpm_branch = pnpm_branch?;
        let mut brew_branch = brew_branch?;
        let (gradle_home, mut gradle_branch) = gradle_branch?;
        let mut go_branch = go_branch?;
        let mut obsolete_branch = obsolete_branch?;
        let mut diagnostics = Vec::new();
        for branch in [
            &mut pnpm_branch,
            &mut npm_branch,
            &mut brew_branch,
            &mut obsolete_branch,
        ] {
            other_findings.append(&mut branch.findings);
        }
        let mut go_findings = std::mem::take(&mut go_branch.findings);
        for branch in [
            &mut pnpm_branch,
            &mut npm_branch,
            &mut brew_branch,
            &mut gradle_branch,
            &mut go_branch,
            &mut obsolete_branch,
        ] {
            unread.append(&mut branch.unread);
            diagnostics.append(&mut branch.diagnostics);
        }

        let gradle_home_ref = gradle_home.as_ref().map(|path| path.as_deref());
        let mut gradle_running: Option<Result<Vec<u32>, String>> = None;
        for list in [&mut other_findings, &mut go_findings] {
            filter_non_gradle_findings(
                list,
                &ctx.home,
                gradle_home_ref,
                &mut gradle_running,
                gradle_processes,
                &mut unread,
                &mut diagnostics,
            );
        }

        let mut findings = other_findings;
        findings.append(&mut gradle_branch.findings);
        findings.append(&mut go_findings);
        deduplicate_findings(&mut findings);
        for (level, message) in diagnostics {
            ctx.diagnostic(level, message);
        }
        let installs = InstallCaches::new(&ctx.home, npm_reported);
        findings.retain(|finding| {
            let Some(target) = finding.target() else {
                return true;
            };
            match installs.reached_by(target, finding.authority()) {
                Ok(None) => true,
                Ok(Some(install)) => {
                    ctx.diagnostic(
                        "warn",
                        format!(
                            "leaving {} out: it holds or lies inside {}, where npm or pnpm keep installs a running tool loads",
                            target.display(),
                            install.display()
                        ),
                    );
                    false
                }
                Err(error) => {
                    unread.push(UnreadFolder::new(target, &error));
                    false
                }
            }
        });
        if !unread.is_empty() {
            findings.push(unread_folders_finding("caches", &unread));
        }
        Ok(findings)
    }

    fn apply(&self, findings: &[Finding], ctx: &Ctx) -> Result<ApplyOutcome> {
        let mut outcome = ApplyOutcome::new(self.name());
        // Asked afresh, never taken from the preview; an `npm` that fails now
        // leaves npm's default folders as the install caches judged.
        let installs = InstallCaches::new(&ctx.home, npm_reported_root(ctx).unwrap_or(None));
        for finding in findings {
            if !matches!(finding.action, Action::Trash | Action::Shred) {
                continue;
            }
            let result = (|| -> Result<()> {
                let guards = authorize_cache_finding(finding, ctx, &installs)?;
                if let Some(target) = finding.target() {
                    if guards.gradle {
                        // Probed again at each finding: a build can start while
                        // earlier caches are removed.
                        let running = gradle_processes()?;
                        if !running.is_empty() {
                            anyhow::bail!(
                                "refusing {} while Gradle is running ({} process(es)); `gradle --stop` ends its daemons",
                                finding.label,
                                running.len()
                            );
                        }
                    }
                    if guards.go_modules {
                        go_removal_preflight(target)?;
                    }
                    if let Some(editor) = guards.obsolete_editor {
                        let running = editor_processes(editor)?;
                        if !running.is_empty() {
                            anyhow::bail!(
                                "refusing {} while {} is running ({} process(es)); quit the editor first",
                                finding.label,
                                editor.display_name,
                                running.len()
                            );
                        }
                    }
                }
                let uv_cache = ctx.home.join(UV_CACHE);
                if finding.target() == Some(uv_cache.as_path()) {
                    // Held until the cache has moved, then released on drop;
                    // holding it is also what lets the sink tolerate uv's
                    // source-distribution marker. Taking it creates the lock
                    // file, so the stop is decided once, before it, for the
                    // whole attempt: refused here with nothing created, or
                    // admitted through `journal::begin` once the lock exists.
                    let _admission = crate::journal::admit(ctx)?;
                    let lock = crate::safety::lock_uv_cache(&uv_cache)?;
                    return apply_uv_cache_finding(self.name(), finding, ctx, &lock);
                }
                apply_filesystem_finding(self.name(), finding, ctx)
            })()
            .with_context(|| format!("failed to remove {}", finding.label));
            // One refused cache must not abandon the rest of the previewed plan.
            // The list spans unrelated tools, and one entry can be refused for a
            // reason of its own — uv busy with its cache, a nested repository —
            // which would otherwise block every cache listed after it. Each
            // failure is still recorded, so the run reports nonzero.
            if let Err(error) = result {
                outcome.fail(error);
                continue;
            }
            outcome.record(finding, removal_note(finding, &finding.label));
        }
        Ok(outcome)
    }
}

/// Homebrew's cache, whole, or as its direct children when it holds a Git
/// clone. Homebrew's Git download strategy keeps one repository per
/// Git-sourced formula there (`<name>--git`), which the sink never removes, so
/// a cache holding one would always be refused whole. Each clone, judged by
/// its Git marker rather than its name, stays; every other non-empty child is
/// offered. A top-level link into `downloads` is left in place: Homebrew's own
/// `brew cleanup` removes links it finds dangling.
fn brew_cache_findings(
    cache: &Path,
    home: &Path,
    unread: &mut Vec<UnreadFolder>,
) -> Result<Vec<Finding>> {
    const LABEL: &str = "homebrew downloads cache";
    let entries = match std::fs::read_dir(cache) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(error)
                .with_context(|| format!("cannot read homebrew cache {}", cache.display()));
        }
    };
    let mut children = Vec::new();
    let mut clones = 0usize;
    for entry in entries {
        let entry =
            entry.with_context(|| format!("cannot read homebrew cache {}", cache.display()))?;
        let file_type = entry
            .file_type()
            .with_context(|| format!("cannot inspect {}", entry.path().display()))?;
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() && has_git_marker(&entry.path())? {
            clones = clones.saturating_add(1);
            continue;
        }
        children.push(entry.path());
    }
    // Only the standard cache is split, so apply can hold each entry to being
    // its direct child; a relocated `HOMEBREW_CACHE` stays one finding, which
    // the sink refuses whole while it holds a clone.
    if clones == 0 || !is_standard_brew_cache(cache, home) {
        let size = measured(cache, unread);
        return Ok((size.allocated > 0)
            .then(|| {
                cache_finding(LABEL, cache.to_path_buf(), size, 1)
                    .with_authority(TargetAuthority::BrewCache)
            })
            .into_iter()
            .collect());
    }
    children.sort();
    let mut findings = Vec::new();
    for child in children {
        let size = measured(&child, unread);
        if size.allocated == 0 {
            continue;
        }
        let name = child
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let note = format!(
            "{}; the {clones} Git clone(s) Homebrew keeps for Git-sourced formulae, such as `<name>--git`, stay",
            cache_note(&child)
        );
        findings.push(
            Finding::sized(
                format!("{LABEL}: {name}"),
                Some(child),
                size,
                note,
                escalate(1, size.allocated),
                Action::Trash,
            )
            .with_authority(TargetAuthority::BrewCacheEntry),
        );
    }
    Ok(findings)
}

/// npm's package store inside its cache folder: npm 12.2.3 `cache clean
/// --force` removes `<cache>/_cacache` and nothing else (`@npmcli/config`
/// `definitions.js`: `flatOptions.cache = join(cache, '_cacache')`, the npx
/// cache being `join(cache, '_npx')`).
const NPM_STORE: &str = "_cacache";

fn pnpm_cache(home: &Path) -> PathBuf {
    home.join("Library/Caches").join(crate::safety::PNPM_CACHE)
}

/// Whether `name` is a folder pnpm keeps package metadata in. `in_version` is
/// whether it sits in a `v<digits>` folder (pnpm 11.27.0 `v11/metadata`,
/// `v11/metadata-full`, `v11/metadata-full-filtered`) rather than directly in
/// the cache (the earlier `metadata-v1.3`, `metadata-full-v1.3`,
/// `metadata-ff-v1.3`).
fn is_pnpm_metadata_name(name: &OsStr, in_version: bool) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    if in_version {
        return matches!(
            name,
            "metadata" | "metadata-full" | "metadata-full-filtered"
        );
    }
    ["metadata-v", "metadata-full-v", "metadata-ff-v"]
        .iter()
        .filter_map(|prefix| name.strip_prefix(prefix))
        .any(|version| {
            version
                .split('.')
                .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
        })
}

fn is_pnpm_version_name(name: &OsStr) -> bool {
    name.to_str()
        .and_then(|name| name.strip_prefix('v'))
        .is_some_and(|digits| {
            !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn real_subfolders(folder: &Path) -> Result<Vec<PathBuf>> {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(error).with_context(|| format!("cannot read {}", folder.display()));
        }
    };
    let mut folders = Vec::new();
    for entry in entries {
        let entry = entry.with_context(|| format!("cannot read {}", folder.display()))?;
        let file_type = entry
            .file_type()
            .with_context(|| format!("cannot inspect {}", entry.path().display()))?;
        if file_type.is_dir() {
            folders.push(entry.path());
        }
    }
    folders.sort();
    Ok(folders)
}

/// pnpm's metadata folders, each its own finding. Its `cacheDir` also holds
/// the packages `pnpm dlx` installed, which a running `dlx` command loads, so
/// the cache is never offered whole; anything pnpm does not name as metadata
/// stays.
fn pnpm_metadata_findings(home: &Path, unread: &mut Vec<UnreadFolder>) -> Result<Vec<Finding>> {
    let cache = pnpm_cache(home);
    let mut targets = Vec::new();
    for child in real_subfolders(&cache)? {
        let name = child.file_name().unwrap_or_default();
        if is_pnpm_metadata_name(name, false) {
            targets.push(child);
        } else if is_pnpm_version_name(name) {
            targets.extend(real_subfolders(&child)?.into_iter().filter(|folder| {
                is_pnpm_metadata_name(folder.file_name().unwrap_or_default(), true)
            }));
        }
    }
    let mut findings = Vec::new();
    for target in targets {
        let size = measured(&target, unread);
        if size.allocated == 0 {
            continue;
        }
        let name = target
            .strip_prefix(&cache)
            .unwrap_or(&target)
            .display()
            .to_string();
        let mut finding = cache_finding(&format!("pnpm metadata cache: {name}"), target, size, 3)
            .with_authority(TargetAuthority::PnpmMetadata);
        finding.note = "package metadata pnpm fetches again on next install; its `dlx` \
                        installs stay, since a running `pnpm dlx` command loads them"
            .to_string();
        findings.push(finding);
    }
    Ok(findings)
}

/// The shape `pnpm_metadata_findings` offers a folder in, asked again at
/// apply: a real directory named as metadata, directly in pnpm's cache or in a
/// real `v<digits>` folder there.
fn is_pnpm_metadata(target: &Path, home: &Path) -> Result<bool> {
    let cache = pnpm_cache(home);
    let (Some(parent), Some(name)) = (target.parent(), target.file_name()) else {
        return Ok(false);
    };
    let shaped = if parent == cache {
        is_pnpm_metadata_name(name, false)
    } else {
        parent.parent() == Some(cache.as_path())
            && parent.file_name().is_some_and(is_pnpm_version_name)
            && is_pnpm_metadata_name(name, true)
            && std::fs::symlink_metadata(parent)
                .with_context(|| format!("cannot inspect {}", parent.display()))?
                .is_dir()
    };
    Ok(shaped
        && std::fs::symlink_metadata(target)
            .with_context(|| format!("cannot inspect {}", target.display()))?
            .is_dir())
}

/// A cache's size, or 0 with the cache recorded in `unread` when it cannot be
/// measured: an unreadable folder, or a size that overflows. Only a cache that
/// does not exist (`dir_measure` yields 0) is an ordinary empty one.
fn measured(path: &Path, unread: &mut Vec<UnreadFolder>) -> Size {
    dir_measure(path).unwrap_or_else(|error| {
        unread.push(UnreadFolder::new(path, &error));
        Size::default()
    })
}

fn cache_finding(label: &str, path: PathBuf, size: impl Into<Size>, danger: u8) -> Finding {
    let size = size.into();
    let note = cache_note(&path);
    Finding::sized(
        label,
        Some(path),
        size,
        note,
        escalate(danger, size.allocated),
        Action::Trash,
    )
}

/// What removing one cache costs. Not every entry is a download: an editor
/// index or a compiler cache is rebuilt locally, so the default note does not
/// say "re-downloads". A few owners rebuild only when a command is run, and the
/// note names that command rather than promising a rebuild that never comes.
fn cache_note(path: &Path) -> String {
    match crate::safety::REBUILT_BY_COMMAND
        .iter()
        .find(|(relative, _)| path.ends_with(Path::new("Library/Caches").join(relative)))
    {
        Some((_, command)) => format!(
            "not rebuilt by its next use; a large cache costs bandwidth{}",
            crate::report::comes_back_note(Some(command))
        ),
        None => {
            "regenerated automatically on next use; a large cache costs bandwidth or rebuild time"
                .to_string()
        }
    }
}

/// Which owner-specific checks an authorized finding needs before the sink.
/// Guards are additive so overlapping authorities (such as `GOMODCACHE`
/// pointing at a Gradle cache) cannot skip another owner's liveness or
/// repository boundary.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct CacheGuards {
    gradle: bool,
    go_modules: bool,
    obsolete_editor: Option<&'static ObsoleteEditor>,
}

fn authorize_cache_finding(
    finding: &Finding,
    ctx: &Ctx,
    installs: &InstallCaches,
) -> Result<CacheGuards> {
    let home = &ctx.home;
    let target = finding
        .target()
        .ok_or_else(|| anyhow::anyhow!("cache finding missing internal target"))?;
    let mut guards = CacheGuards::default();
    let authorized = match finding.authority() {
        TargetAuthority::Standard => {
            let builtin = is_builtin_cache_root(target, home);
            let go_modules = if holds_go_download_cache(target)? {
                go_module_cache(ctx, None)?.is_some_and(|cache| cache == target)
            } else {
                false
            };
            let gradle = is_gradle_cache(target, home)?;
            guards.go_modules = go_modules;
            guards.gradle = gradle;
            builtin || go_modules || gradle
        }
        TargetAuthority::NpmCacheStore => {
            owner_cache_path("npm", &["config", "get", "cache"], NPM_QUIET, ctx)?
                .is_some_and(|root| is_npm_store(target, &root))
        }
        TargetAuthority::PnpmMetadata => is_pnpm_metadata(target, home)?,
        TargetAuthority::BrewCache => is_eligible_owner_cache("brew", target, home),
        TargetAuthority::BrewCacheEntry => is_brew_cache_entry(target, home)?,
        TargetAuthority::ObsoleteExtension => {
            if let Some(editor) = authorize_obsolete_extension(target, home)? {
                guards.obsolete_editor = Some(editor);
                true
            } else {
                false
            }
        }
    };
    if !authorized {
        anyhow::bail!(
            "cache target is outside its authorized namespace: {}",
            target.display()
        );
    }
    if let Some(install) = installs.reached_by(target, finding.authority())? {
        anyhow::bail!(
            "refusing {}: it holds or lies inside {}, where npm or pnpm keep installs a running tool loads",
            target.display(),
            install.display()
        );
    }
    if let Some(gradle) = gradle_user_home(home)?
        && overlaps_gradle(target, &gradle)?
    {
        if gradle_home_in_repository(&gradle, home)? {
            anyhow::bail!(
                "refusing {}: it overlaps the Gradle user home {} inside a Git repository",
                target.display(),
                gradle.display()
            );
        }
        guards.gradle = true;
    }
    Ok(guards)
}

/// A finding for a cache whose owner could not be asked: it offers nothing,
/// and the run reports failure, while the other caches are still offered.
fn not_judged(subject: &str, error: &anyhow::Error) -> Finding {
    error_finding(
        format!("{subject} not judged"),
        format!("cannot judge the {subject}: {error:#}"),
    )
}

/// Gradle's user home: `GRADLE_USER_HOME`, by default `~/.gradle` (Gradle 9.8.1
/// "Gradle User Home"), resolved to its real path either way, since the sink
/// refuses a target below a link. `None` when the variable is relative, which
/// would be read against whatever folder devtrim started in, or when the folder
/// is not inside the home folder. The home itself is never a target: it also
/// holds `gradle.properties` and `init.d`.
fn gradle_user_home(home: &Path) -> Result<Option<PathBuf>> {
    let configured =
        std::env::var_os("GRADLE_USER_HOME").map_or_else(|| home.join(".gradle"), PathBuf::from);
    if !configured.is_absolute() {
        return Ok(None);
    }
    let resolved = resolved_owner_path("gradle", configured)?;
    Ok(normalized_absolute(&resolved).filter(|path| path.starts_with(home) && path != home))
}

fn is_gradle_cache(target: &Path, home: &Path) -> Result<bool> {
    let Some(gradle) = gradle_user_home(home)? else {
        return Ok(false);
    };
    for entry in GRADLE {
        if target == gradle.join(entry.relative) {
            if gradle_home_in_repository(&gradle, home)? {
                return Ok(false);
            }
            return holds_gradle_layout(entry.relative, target);
        }
    }
    Ok(false)
}

/// A Gradle user home inside a Git repository holds the repository's data,
/// not Gradle's: `GRADLE_USER_HOME` alone never makes a folder a cache.
fn gradle_home_in_repository(gradle: &Path, home: &Path) -> Result<bool> {
    Ok(super::project::has_git_marker(gradle)?
        || super::project::owning_repo(gradle, home)?.is_some())
}

/// Whether `target` equals, lies inside, or contains `candidate`, judged by
/// normalized path, canonical path, and `(dev, ino)` across ancestors so
/// symlinks and APFS case-folded spellings cannot separate overlapping roots.
fn paths_overlap(target: &Path, candidate: &Path) -> Result<bool> {
    use std::os::unix::fs::MetadataExt as _;

    if let (Some(norm_target), Some(norm_candidate)) =
        (normalized_absolute(target), normalized_absolute(candidate))
        && (norm_target.starts_with(&norm_candidate) || norm_candidate.starts_with(&norm_target))
    {
        return Ok(true);
    }
    let stat_id =
        |path: &Path| std::fs::metadata(path).map(|metadata| (metadata.dev(), metadata.ino()));
    let not_found = |error: &std::io::Error| error.kind() == std::io::ErrorKind::NotFound;
    let target_id = match stat_id(target) {
        Ok(id) => id,
        Err(error) if not_found(&error) => return Ok(false),
        Err(error) => {
            return Err(error).with_context(|| format!("cannot inspect {}", target.display()));
        }
    };
    let candidate_id = match stat_id(candidate) {
        Ok(id) => id,
        Err(error) if not_found(&error) => return Ok(false),
        Err(error) => {
            return Err(error).with_context(|| format!("cannot inspect {}", candidate.display()));
        }
    };
    let real_target = std::fs::canonicalize(target)
        .with_context(|| format!("cannot resolve {}", target.display()))?;
    let real_candidate = std::fs::canonicalize(candidate)
        .with_context(|| format!("cannot resolve {}", candidate.display()))?;
    if real_target.starts_with(&real_candidate) || real_candidate.starts_with(&real_target) {
        return Ok(true);
    }
    for (start, id) in [
        (real_candidate.as_path(), target_id),
        (real_target.as_path(), candidate_id),
    ] {
        for folder in start.ancestors() {
            match stat_id(folder) {
                Ok(found) if found == id => return Ok(true),
                Ok(_) => {}
                Err(error) if not_found(&error) => {}
                Err(error) => {
                    return Err(error)
                        .with_context(|| format!("cannot inspect {}", folder.display()));
                }
            }
        }
    }
    Ok(false)
}

/// Whether `target` overlaps Gradle's user home or either of its cache folders.
fn overlaps_gradle(target: &Path, gradle: &Path) -> Result<bool> {
    if paths_overlap(target, gradle)? {
        return Ok(true);
    }
    for entry in GRADLE {
        if paths_overlap(target, &gradle.join(entry.relative))? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Filters non-Gradle findings so another cache authority (such as Go) cannot
/// offer a target overlapping an active, repository-owned, or unreadable
/// Gradle home/cache.
fn filter_non_gradle_findings<F>(
    entries: &mut Vec<Finding>,
    home: &Path,
    gradle_home: std::result::Result<Option<&Path>, &anyhow::Error>,
    gradle_running: &mut Option<Result<Vec<u32>, String>>,
    probe_gradle: F,
    unread: &mut Vec<UnreadFolder>,
    diagnostics: &mut Vec<(&'static str, String)>,
) where
    F: Fn() -> Result<Vec<u32>>,
{
    let gradle = match gradle_home {
        Ok(Some(gradle)) => gradle,
        Ok(None) => return,
        Err(error) => {
            let mut kept = Vec::with_capacity(entries.len());
            for entry in entries.drain(..) {
                if let Some(target) = entry.target() {
                    diagnostics.push((
                        "warn",
                        format!(
                            "leaving {} out: cannot verify overlap with Gradle user home ({error:#})",
                            target.display()
                        ),
                    ));
                } else {
                    kept.push(entry);
                }
            }
            *entries = kept;
            return;
        }
    };
    let mut kept = Vec::with_capacity(entries.len());
    for entry in entries.drain(..) {
        let Some(target) = entry.target() else {
            kept.push(entry);
            continue;
        };
        let overlaps = match overlaps_gradle(target, gradle) {
            Ok(overlaps) => overlaps,
            Err(error) => {
                unread.push(UnreadFolder::new(target, &error));
                continue;
            }
        };
        if !overlaps {
            kept.push(entry);
            continue;
        }
        match gradle_home_in_repository(gradle, home) {
            Ok(true) => {
                diagnostics.push((
                    "warn",
                    format!(
                        "leaving {} out: it overlaps the Gradle user home {} inside a Git repository",
                        target.display(),
                        gradle.display()
                    ),
                ));
                continue;
            }
            Ok(false) => {}
            Err(error) => {
                unread.push(UnreadFolder::new(target, &error));
                continue;
            }
        }
        let running = gradle_running
            .get_or_insert_with(|| probe_gradle().map_err(|error| format!("{error:#}")));
        match running {
            Ok(pids) if pids.is_empty() => kept.push(entry),
            Ok(pids) => {
                diagnostics.push((
                    "info",
                    format!(
                        "leaving {} out: Gradle is running ({} process(es)); skipping overlapping cache until `gradle --stop` ends its daemons",
                        target.display(),
                        pids.len()
                    ),
                ));
            }
            Err(message) => {
                unread.push(UnreadFolder::new(target, &anyhow::anyhow!("{message}")));
            }
        }
    }
    *entries = kept;
}

/// Drops duplicate findings naming the same target path or filesystem identity,
/// preserving the first finding in branch order.
fn deduplicate_findings(entries: &mut Vec<Finding>) {
    use std::collections::HashSet;
    use std::os::unix::fs::MetadataExt as _;

    let mut seen_paths = HashSet::new();
    let mut seen_ids = HashSet::new();
    let mut unique = Vec::with_capacity(entries.len());
    for entry in entries.drain(..) {
        let Some(target) = entry.target() else {
            unique.push(entry);
            continue;
        };
        let id = std::fs::symlink_metadata(target)
            .ok()
            .map(|metadata| (metadata.dev(), metadata.ino()));
        if seen_paths.contains(target) || id.is_some_and(|identity| seen_ids.contains(&identity)) {
            continue;
        }
        seen_paths.insert(target.to_path_buf());
        if let Some(identity) = id {
            seen_ids.insert(identity);
        }
        unique.push(entry);
    }
    *entries = unique;
}

/// Whether one of Gradle's entries holds what Gradle writes there, per the
/// Gradle 9.8.1 user-home layout (docs.gradle.org "Gradle User Home"):
/// `caches/modules-2`, the shared dependency cache, and wrapper distributions
/// named `gradle-<version>-bin` or `gradle-<version>-all` under
/// `wrapper/dists`. A folder that only shares the name holds neither.
fn holds_gradle_layout(relative: &str, path: &Path) -> Result<bool> {
    let real_directory = |candidate: &Path| match std::fs::symlink_metadata(candidate) {
        Ok(metadata) => Ok(metadata.is_dir()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error).with_context(|| format!("cannot inspect {}", candidate.display())),
    };
    match relative {
        "caches" => real_directory(&path.join("modules-2")),
        "wrapper/dists" => {
            for entry in std::fs::read_dir(path)
                .with_context(|| format!("cannot read {}", path.display()))?
            {
                let entry = entry.with_context(|| format!("cannot read {}", path.display()))?;
                let name = entry.file_name();
                let name = name.to_string_lossy();
                let distribution = name.starts_with("gradle-")
                    && (name.ends_with("-bin") || name.ends_with("-all"));
                if distribution && real_directory(&entry.path())? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        _ => Ok(false),
    }
}

/// Gradle's own JVM entry points, matched against the whole command line since
/// every one runs as `java`: the daemon `DefaultDaemonStarter` launches
/// (`org.gradle.launcher.daemon.bootstrap.GradleDaemon`), a build run without
/// one (`org.gradle.launcher.GradleMain`), and the Wrapper
/// (`org.gradle.wrapper.GradleWrapperMain`), per gradle/gradle 4c8b4c5.
const GRADLE_PROCESS_PATTERN: &str = "org\\.gradle\\.(launcher\\.daemon\\.bootstrap\\.GradleDaemon|launcher\\.GradleMain|wrapper\\.GradleWrapperMain)";

/// The Gradle processes running now. Gradle locks its caches only among its
/// own processes and cleans them itself when its daemon stops (Gradle 9.8.1
/// "Dependency caching", "Gradle User Home and Cache Cleanup"), so devtrim,
/// which takes no part in that locking, refuses them while any Gradle process
/// runs. A probe that fails refuses as well. `-a` keeps a Gradle build that
/// started devtrim visible to the probe.
fn gradle_processes() -> Result<Vec<u32>> {
    let uid = rustix::process::getuid().as_raw().to_string();
    crate::safety::pgrep_pids(
        std::process::Command::new("pgrep").args(["-a", "-U", &uid, "-f", GRADLE_PROCESS_PATTERN]),
        PROBE_TIMEOUT,
        "the Gradle process probe",
    )
    .context("the Gradle process probe failed")
}

/// Gradle's caches and Wrapper distributions, unless a Gradle process runs.
fn gradle_findings(
    home: &Path,
    gradle_home: std::result::Result<&Option<PathBuf>, &anyhow::Error>,
    unread: &mut Vec<UnreadFolder>,
    diagnostics: &mut Vec<(&'static str, String)>,
) -> Vec<Finding> {
    let gradle = match gradle_home {
        Ok(Some(gradle)) => gradle,
        Ok(None) => {
            diagnostics.push((
                "warn",
                "the Gradle user home (GRADLE_USER_HOME, or ~/.gradle and where it links) is not a folder inside the home folder; skipping Gradle's caches".to_string(),
            ));
            return Vec::new();
        }
        Err(error) => return vec![not_judged("Gradle caches", error)],
    };
    match gradle_home_in_repository(gradle, home) {
        Ok(false) => {}
        Ok(true) => {
            diagnostics.push((
                "warn",
                format!(
                    "the Gradle user home {} is inside a Git repository; skipping Gradle's caches",
                    gradle.display()
                ),
            ));
            return Vec::new();
        }
        Err(error) => return vec![not_judged("Gradle caches", &error)],
    }
    let mut present = Vec::new();
    for entry in GRADLE {
        let path = gradle.join(entry.relative);
        match std::fs::symlink_metadata(&path) {
            Ok(_) => match holds_gradle_layout(entry.relative, &path) {
                Ok(true) => present.push((entry.label, path)),
                Ok(false) => {}
                Err(error) => unread.push(UnreadFolder::new(&path, &error)),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => unread.push(UnreadFolder::new(&path, &error.into())),
        }
    }
    if present.is_empty() {
        return Vec::new();
    }
    match gradle_processes() {
        Ok(running) if running.is_empty() => {}
        Ok(running) => {
            diagnostics.push((
                "info",
                format!(
                    "Gradle is running ({} process(es)); skipping its caches until `gradle --stop` ends its daemons",
                    running.len()
                ),
            ));
            return Vec::new();
        }
        Err(error) => return vec![not_judged("Gradle caches", &error)],
    }
    present
        .into_iter()
        .filter_map(|(label, path)| {
            let size = measured(&path, unread);
            (size.allocated > 0).then(|| cache_finding(label, path, size, 3))
        })
        .collect()
}

/// The Go module cache `go env GOMODCACHE` reports (go.dev/ref/mod "Module
/// cache": by default `$GOPATH/pkg/mod`; `go clean -modcache` is Go's own
/// removal, and modules missing from it are downloaded again). It is judged
/// like the other owner-reported roots: resolved first, and trusted only inside
/// the home folder and only when it holds Go's download cache
/// (`cache/download`), the layout that reference documents, so a `go` answering
/// with any other folder offers nothing. `GOTOOLCHAIN=local` keeps the query on
/// the installed toolchain: a `go.mod` asking for a newer Go would otherwise
/// make `go` download one (go.dev/doc/toolchain). `go` absent, or no cache yet,
/// is nothing to offer; `go` failing is an error for this cache alone.
fn go_module_cache(
    ctx: &Ctx,
    diagnostics: Option<&mut Vec<(&'static str, String)>>,
) -> Result<Option<PathBuf>> {
    let Some(path) = command_path(
        "go",
        &["env", "GOMODCACHE"],
        &ctx.home,
        &[("GOTOOLCHAIN", "local")],
    )?
    else {
        return Ok(None);
    };
    validate_go_module_cache(path, &ctx.home, diagnostics)
}

fn validate_go_module_cache(
    path: PathBuf,
    home: &Path,
    diagnostics: Option<&mut Vec<(&'static str, String)>>,
) -> Result<Option<PathBuf>> {
    let path = resolved_owner_path("go", path)?;
    match std::fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(error).with_context(|| format!("cannot inspect {}", path.display()));
        }
        Ok(_) => {}
    }
    let corroborated = holds_go_download_cache(&path)?;
    let inside_home =
        normalized_absolute(&path).is_some_and(|cache| cache.starts_with(home) && cache != home);
    if !(corroborated && inside_home) {
        if let Some(diagnostics) = diagnostics {
            diagnostics.push((
                "warn",
                format!(
                    "`go` reports module cache {} outside the home folder or without Go's `cache/download`; skipping",
                    path.display()
                ),
            ));
        }
        return Ok(None);
    }
    if super::project::has_git_marker(&path)? || super::project::owning_repo(&path, home)?.is_some()
    {
        if let Some(diagnostics) = diagnostics {
            diagnostics.push((
                "warn",
                format!(
                    "`go` reports module cache {} inside a Git repository; skipping",
                    path.display()
                ),
            ));
        }
        return Ok(None);
    }
    Ok(Some(path))
}

/// Whether `path` holds Go's download cache, `cache/download`, as a real folder.
fn holds_go_download_cache(path: &Path) -> Result<bool> {
    let download = path.join("cache/download");
    match std::fs::symlink_metadata(&download) {
        Ok(metadata) => Ok(metadata.is_dir()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error).with_context(|| format!("cannot inspect {}", download.display())),
    }
}

/// Go makes most module-cache folders read-only, so `rm -r` "fails, since files
/// can't be removed without first making their parent directories writable"
/// (go.dev/ref/mod "go clean -modcache"). A move to the Trash renames the cache
/// folder alone, which needs only that folder to be writable. A permanent
/// removal deletes every file; the sink's preflight refuses it whole when any
/// folder in the tree is read-only, before anything is removed.
fn go_removal_preflight(target: &Path) -> Result<()> {
    let writable = |path: &Path| match rustix::fs::access(path, rustix::fs::Access::WRITE_OK) {
        Ok(()) => Ok(true),
        Err(rustix::io::Errno::ACCESS) => Ok(false),
        Err(error) => Err(std::io::Error::from(error))
            .with_context(|| format!("cannot check whether {} is writable", path.display())),
    };
    if !writable(target)? {
        anyhow::bail!(
            "refusing the Go module cache: {} is read-only, so it cannot be moved; `go clean -modcache` removes it",
            target.display()
        );
    }
    Ok(())
}

/// Whether `cache` is Homebrew's standard cache folder, the only one split.
fn is_standard_brew_cache(cache: &Path, home: &Path) -> bool {
    normalized_absolute(cache)
        .zip(normalized_absolute(&home.join("Library/Caches/Homebrew")))
        .is_some_and(|(cache, standard)| cache == standard)
}

/// The shape `brew_cache_findings` offers a child in: directly inside the
/// standard Homebrew cache, neither a link nor a Git repository.
fn is_brew_cache_entry(target: &Path, home: &Path) -> Result<bool> {
    let Some(parent) = target.parent() else {
        return Ok(false);
    };
    if !is_standard_brew_cache(parent, home) {
        return Ok(false);
    }
    let metadata = std::fs::symlink_metadata(target)
        .with_context(|| format!("cannot inspect {}", target.display()))?;
    if metadata.file_type().is_symlink() {
        return Ok(false);
    }
    Ok(!(metadata.is_dir() && has_git_marker(target)?))
}

/// The folders where npm and pnpm keep installs a running tool loads (Mole
/// I-11): npm's cache folder, which holds `_npx`, at both defaults and wherever
/// `npm config get cache` reports it, even a root too unusual to offer from;
/// and pnpm's cache, which holds `dlx`, at its macOS default and at
/// `$XDG_CACHE_HOME/pnpm`, where pnpm moves it when that variable is set.
/// pnpm's own `cache-dir` setting is not asked.
struct InstallCaches {
    npm: Vec<PathBuf>,
    pnpm: Vec<PathBuf>,
}

impl InstallCaches {
    fn new(home: &Path, npm_reported: Option<PathBuf>) -> Self {
        let mut npm = vec![home.join(".npm"), home.join(".cache/npm")];
        npm.extend(npm_reported);
        let mut pnpm = vec![pnpm_cache(home)];
        pnpm.extend(
            std::env::var_os("XDG_CACHE_HOME")
                .map(PathBuf::from)
                .filter(|xdg| xdg.is_absolute())
                .map(|xdg| xdg.join("pnpm")),
        );
        Self { npm, pnpm }
    }

    /// The install cache `target` reaches, if any: one it holds, or one it lies
    /// inside that its own authority does not own (npm's store sits in npm's
    /// cache folder, pnpm's metadata in pnpm's). Every cache authority is
    /// judged by it, at scan and at apply. Folders are compared by device and
    /// inode and each install cache through its real folder, so a case
    /// spelling or a cache linked into another owner's folder is caught; one
    /// that cannot be read refuses `target` rather than passing it.
    fn reached_by(&self, target: &Path, authority: TargetAuthority) -> Result<Option<&Path>> {
        use std::os::unix::fs::MetadataExt as _;

        let identity = |candidate: &Path| {
            std::fs::metadata(candidate).map(|metadata| (metadata.dev(), metadata.ino()))
        };
        let not_found = |error: &std::io::Error| error.kind() == std::io::ErrorKind::NotFound;
        let target_id = match identity(target) {
            Ok(id) => id,
            Err(error) if not_found(&error) => return Ok(None),
            Err(error) => {
                return Err(error).with_context(|| format!("cannot inspect {}", target.display()));
            }
        };
        let npm = self
            .npm
            .iter()
            .map(|cache| (cache, authority == TargetAuthority::NpmCacheStore));
        let pnpm = self
            .pnpm
            .iter()
            .map(|cache| (cache, authority == TargetAuthority::PnpmMetadata));
        for (cache, owned) in npm.chain(pnpm) {
            let cache_id = match identity(cache) {
                Ok(id) => id,
                Err(error) if not_found(&error) => continue,
                Err(error) => {
                    return Err(error)
                        .with_context(|| format!("cannot inspect {}", cache.display()));
                }
            };
            let real = std::fs::canonicalize(cache)
                .with_context(|| format!("cannot resolve {}", cache.display()))?;
            let holds = real
                .ancestors()
                .any(|folder| identity(folder).is_ok_and(|id| id == target_id));
            let inside = !owned
                && target
                    .ancestors()
                    .any(|folder| identity(folder).is_ok_and(|id| id == cache_id));
            if holds || inside {
                return Ok(Some(cache));
            }
        }
        Ok(None)
    }
}

/// npm's store is exactly `<root>/_cacache`, `root` being the cache folder npm
/// reports: the one folder `npm cache clean --force` removes.
fn is_npm_store(target: &Path, root: &Path) -> bool {
    target.file_name() == Some(OsStr::new(NPM_STORE)) && target.parent() == Some(root)
}

const MAX_OBSOLETE_MANIFEST_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ObsoleteEditor {
    display_name: &'static str,
    extensions_relative: &'static str,
    process_pattern: &'static str,
}

/// Editors that record superseded extension directories as `{"<dir>": true}` in
/// `<extensions>/.obsolete` (VS Code `extensionsScanner.ts`). Each entry is
/// refused while its editor runs, and only direct non-symlink subdirectories
/// marked `true` are authorized.
const OBSOLETE_EDITORS: &[ObsoleteEditor] = &[
    ObsoleteEditor {
        display_name: "VS Code",
        extensions_relative: ".vscode/extensions",
        process_pattern: r"/Visual Studio Code\.app/Contents/",
    },
    ObsoleteEditor {
        display_name: "Cursor",
        extensions_relative: ".cursor/extensions",
        process_pattern: r"/Cursor\.app/Contents/",
    },
];

fn editor_processes(editor: &ObsoleteEditor) -> Result<Vec<u32>> {
    let uid = rustix::process::getuid().as_raw().to_string();
    crate::safety::pgrep_pids(
        std::process::Command::new("pgrep").args(["-a", "-U", &uid, "-f", editor.process_pattern]),
        PROBE_TIMEOUT,
        editor.display_name,
    )
    .with_context(|| format!("the {} process probe failed", editor.display_name))
}

/// Parses an editor `.obsolete` JSON manifest strictly:
/// - rejects inputs larger than `MAX_OBSOLETE_MANIFEST_BYTES`,
/// - requires a top-level JSON object,
/// - keeps ONLY keys whose value is exact boolean `true` and whose name is a
///   single normal path segment (rejecting `/`, `\`, `.`, `..`, NUL, empty, or
///   ASCII-case `.git`).
pub(crate) fn parse_obsolete_extensions(bytes: &[u8]) -> Result<Vec<String>> {
    if bytes.len() as u64 > MAX_OBSOLETE_MANIFEST_BYTES {
        anyhow::bail!(".obsolete manifest exceeds {MAX_OBSOLETE_MANIFEST_BYTES} byte safety cap");
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).context("cannot parse .obsolete manifest as JSON")?;
    let Some(map) = value.as_object() else {
        anyhow::bail!(".obsolete manifest must be a JSON object");
    };
    let mut names = Vec::new();
    for (key, entry_val) in map {
        if entry_val != &serde_json::Value::Bool(true) {
            continue;
        }
        if is_safe_obsolete_dir_name(key) {
            names.push(key.clone());
        }
    }
    names.sort();
    names.dedup();
    Ok(names)
}

fn is_safe_obsolete_dir_name(name: &str) -> bool {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains(['/', '\\', '\0'])
        || name.eq_ignore_ascii_case(".git")
    {
        return false;
    }
    let mut components = Path::new(name).components();
    matches!(components.next(), Some(std::path::Component::Normal(_)))
        && components.next().is_none()
}

/// Reads `<extensions_dir>/.obsolete` without following symlinks and without
/// blocking on FIFOs. Returns `Ok(None)` when the manifest does not exist.
fn read_obsolete_manifest(extensions_dir: &Path) -> Result<Option<Vec<String>>> {
    use rustix::fs::{Mode, OFlags};
    use std::io::Read as _;

    let manifest_path = extensions_dir.join(".obsolete");
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let fd = match rustix::fs::open(&manifest_path, flags, Mode::empty()) {
        Ok(fd) => fd,
        Err(rustix::io::Errno::NOENT | rustix::io::Errno::NOTDIR) => return Ok(None),
        Err(error) => {
            return Err(std::io::Error::from(error)).with_context(|| {
                format!("cannot open .obsolete manifest {}", manifest_path.display())
            });
        }
    };
    let file = std::fs::File::from(fd);
    let metadata = file
        .metadata()
        .with_context(|| format!("cannot inspect {}", manifest_path.display()))?;
    if !metadata.file_type().is_file() {
        anyhow::bail!(
            "refusing non-regular .obsolete manifest {}",
            manifest_path.display()
        );
    }
    let mut bytes = Vec::new();
    file.take(MAX_OBSOLETE_MANIFEST_BYTES + 1)
        .read_to_end(&mut bytes)
        .with_context(|| format!("cannot read {}", manifest_path.display()))?;
    parse_obsolete_extensions(&bytes).map(Some)
}

fn scan_obsolete_extensions_branch(home: &Path) -> CacheBranchOutput {
    scan_obsolete_extensions_with_probe(home, editor_processes)
}

fn scan_obsolete_extensions_with_probe<F>(home: &Path, probe: F) -> CacheBranchOutput
where
    F: Fn(&ObsoleteEditor) -> Result<Vec<u32>>,
{
    let mut output = CacheBranchOutput::default();
    for editor in OBSOLETE_EDITORS {
        let extensions_dir = home.join(editor.extensions_relative);
        let names = match read_obsolete_manifest(&extensions_dir) {
            Ok(Some(names)) if !names.is_empty() => names,
            Ok(_) => continue,
            Err(error) => {
                output.findings.push(not_judged(
                    &format!("{} obsolete extensions", editor.display_name),
                    &error,
                ));
                continue;
            }
        };
        // Only collect existing non-symlink directories before probing editor liveness.
        let mut candidates = Vec::new();
        for name in names {
            let candidate = extensions_dir.join(&name);
            match std::fs::symlink_metadata(&candidate) {
                Ok(meta) if meta.file_type().is_dir() => candidates.push((name, candidate)),
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => output
                    .unread
                    .push(UnreadFolder::new(&candidate, &error.into())),
            }
        }
        if candidates.is_empty() {
            continue;
        }
        match probe(editor) {
            Ok(pids) if !pids.is_empty() => {
                output.diagnostics.push((
                    "info",
                    format!(
                        "{} is running; skipping {} obsolete extension(s)",
                        editor.display_name,
                        candidates.len()
                    ),
                ));
                continue;
            }
            Ok(_) => {}
            Err(error) => {
                output.findings.push(not_judged(
                    &format!("{} obsolete extensions", editor.display_name),
                    &error,
                ));
                continue;
            }
        }
        for (name, candidate) in candidates {
            let size = measured(&candidate, &mut output.unread);
            if size.allocated == 0 {
                continue;
            }
            let mut finding = Finding::sized(
                format!("{} obsolete extension: {name}", editor.display_name),
                Some(candidate),
                size,
                format!(
                    "marked obsolete in {}/.obsolete; superseded after extension update or removal",
                    editor.extensions_relative
                ),
                escalate(2, size.allocated),
                Action::Trash,
            )
            .with_authority(TargetAuthority::ObsoleteExtension);
            finding.rebuild_cost = Some(crate::report::RebuildCost::None);
            output.findings.push(finding);
        }
    }
    output
}

fn authorize_obsolete_extension(
    target: &Path,
    home: &Path,
) -> Result<Option<&'static ObsoleteEditor>> {
    super::reject_non_normal_raw_path(target, "obsolete extension")?;
    let (Some(parent), Some(leaf)) = (target.parent(), target.file_name().and_then(OsStr::to_str))
    else {
        return Ok(None);
    };
    if !is_safe_obsolete_dir_name(leaf) {
        return Ok(None);
    }
    for editor in OBSOLETE_EDITORS {
        let extensions_dir = home.join(editor.extensions_relative);
        if parent != extensions_dir {
            continue;
        }
        let Some(names) = read_obsolete_manifest(&extensions_dir)? else {
            return Ok(None);
        };
        if !names.iter().any(|name| name == leaf) {
            return Ok(None);
        }
        let meta = std::fs::symlink_metadata(target)
            .with_context(|| format!("cannot inspect {}", target.display()))?;
        if !meta.file_type().is_dir() {
            return Ok(None);
        }
        return Ok(Some(editor));
    }
    Ok(None)
}

fn is_builtin_cache_root(path: &Path, home: &Path) -> bool {
    CACHES.iter().any(|entry| path == home.join(entry.relative))
        || library_caches(home).any(|(_, candidate)| path == candidate)
}
/// Owner-reported paths are trusted only inside the owner's exact cache namespace.
fn is_eligible_owner_cache(program: &str, path: &Path, home: &Path) -> bool {
    let (Some(path), Some(home)) = (normalized_absolute(path), normalized_absolute(home)) else {
        return false;
    };
    match program {
        "npm" => path.starts_with(home.join(".npm")) || path.starts_with(home.join(".cache/npm")),
        "brew" => path.starts_with(home.join("Library/Caches/Homebrew")),
        _ => false,
    }
}

fn normalized_absolute(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::ParentDir => return None,
            std::path::Component::CurDir => {}
            other => normalized.push(other.as_os_str()),
        }
    }
    Some(normalized)
}

/// The home folder is resolved to its real path; an owner answers in the
/// spelling `$HOME` gave it, which may run through a link, so its answer is
/// resolved the same way before it is judged. A cache that does not exist yet
/// holds nothing to offer either way.
fn resolved_owner_path(program: &str, path: PathBuf) -> Result<PathBuf> {
    match path.canonicalize() {
        Ok(real) => Ok(real),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(path),
        Err(error) => {
            Err(error).with_context(|| format!("cannot resolve the cache root `{program}` reports"))
        }
    }
}

/// Asked of `npm` so a preview writes nothing: npm otherwise writes a debug log
/// to `<cache>/_logs` when a command fails and a timestamp file for its update
/// check (npm 12.2.1 `logs-max`, `update-notifier`).
const NPM_QUIET: &[(&str, &str)] = &[
    ("npm_config_logs_max", "0"),
    ("npm_config_update_notifier", "false"),
];

/// The cache folder npm reports, resolved but not yet judged: wherever it is,
/// it holds npm's `_npx`.
fn npm_reported_root(ctx: &Ctx) -> Result<Option<PathBuf>> {
    command_path("npm", &["config", "get", "cache"], &ctx.home, NPM_QUIET)?
        .map(|path| resolved_owner_path("npm", path))
        .transpose()
}

fn owner_cache_path(
    program: &str,
    args: &[&str],
    envs: &[(&str, &str)],
    ctx: &Ctx,
) -> Result<Option<PathBuf>> {
    let Some(path) = command_path(program, args, &ctx.home, envs)? else {
        return Ok(None);
    };
    let mut diagnostics = Vec::new();
    let eligible = eligible_owner_root_into(
        program,
        resolved_owner_path(program, path)?,
        &ctx.home,
        &mut diagnostics,
    );
    for (level, message) in diagnostics {
        ctx.diagnostic(level, message);
    }
    Ok(eligible)
}

fn eligible_owner_root_into(
    program: &str,
    path: PathBuf,
    home: &Path,
    diagnostics: &mut Vec<(&'static str, String)>,
) -> Option<PathBuf> {
    if !is_eligible_owner_cache(program, &path, home) {
        diagnostics.push((
            "warn",
            format!(
                "`{program}` reports cache root {} outside a home cache location; skipping",
                path.display()
            ),
        ));
        return None;
    }
    Some(path)
}

/// Runs from `$HOME` so a project-level `.npmrc` (or `go.mod`) in whatever
/// directory devtrim was started from cannot redirect the reported cache root.
fn command_path(
    program: &str,
    args: &[&str],
    home: &Path,
    envs: &[(&str, &str)],
) -> Result<Option<PathBuf>> {
    let command = format!("`{program} {}`", args.join(" "));
    let output = std::process::Command::new(program)
        .args(args)
        .envs(envs.iter().copied())
        .current_dir(home)
        .output_within(QUERY_TIMEOUT);
    let Some(value) = super::optional_command_stdout(output, &command)? else {
        return Ok(None);
    };
    let value = value.trim();
    if value.is_empty() {
        Ok(None)
    } else {
        Ok(Some(PathBuf::from(value)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_cache_roots_are_program_specific_and_normalized() {
        let home = Path::new("/Users/example");
        for path in [
            home.join(".npm"),
            home.join(".npm/_cacache"),
            home.join(".cache/npm"),
            home.join(".cache/npm/content"),
        ] {
            assert!(is_eligible_owner_cache("npm", &path, home));
        }
        for path in [
            home.join("Library/Caches/Homebrew"),
            home.join("Library/Caches/Homebrew/downloads"),
        ] {
            assert!(is_eligible_owner_cache("brew", &path, home));
        }
        for path in [
            home.to_path_buf(),
            home.join(".cache"),
            home.join(".cache/uv"),
            home.join(".aws"),
            home.join(".config"),
            home.join(".local"),
            home.join("Documents"),
            home.join("Library/Caches"),
            home.join(".npm/../.ssh"),
            home.join(".cache/npm/../../.ssh"),
            PathBuf::from("/tmp/cache"),
            PathBuf::from(".npm"),
        ] {
            assert!(!is_eligible_owner_cache("npm", &path, home));
            assert!(!is_eligible_owner_cache("brew", &path, home));
        }
        assert!(!is_eligible_owner_cache("brew", &home.join(".npm"), home));
        assert!(!is_eligible_owner_cache(
            "npm",
            &home.join("Library/Caches/Homebrew"),
            home,
        ));
    }
    #[test]
    fn apply_reasserts_owner_namespace_and_preserves_sentinel() {
        let fixture = crate::ops::TestFixture::new("devtrim-cache-auth");
        let home = fixture.path().to_path_buf();
        std::fs::create_dir_all(home.join(".aws")).unwrap();
        let home = home.canonicalize().unwrap();
        let sentinel = home.join(".aws/sentinel");
        std::fs::write(&sentinel, "keep").unwrap();
        let finding = Finding::new(
            "forged npm cache",
            Some(home.join(".aws")),
            4,
            "test",
            9,
            Action::Shred,
        )
        .with_authority(TargetAuthority::NpmCacheStore);
        let ctx = Ctx {
            diagnostic_output: crate::safety::DiagnosticOutput::Stderr,
            ..Ctx::for_test(home.clone())
        };

        let outcome = Caches.apply(&[finding], &ctx).unwrap();
        assert_eq!(outcome.summary.items_touched, 0);
        assert_eq!(outcome.errors.len(), 1);
        assert!(sentinel.exists());
        crate::ops::remove_test_path(home);
    }

    /// Homebrew keeps a Git clone per Git-sourced formula inside its cache
    /// (`<name>--git`). The sink never removes a repository, so offering the
    /// cache whole was always refused (observed: 1.1 GB stranded by
    /// `omlx--git`). With a clone inside, the cache is offered as its other
    /// direct children; the clones stay, and apply refuses an entry that is a
    /// clone or a link. Without one, the cache is still one finding.
    #[test]
    fn a_homebrew_cache_holding_a_git_clone_is_offered_around_it() {
        let fixture = crate::ops::TestFixture::new("devtrim-brew-split");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let home = fixture.path().canonicalize().unwrap();
        let cache = home.join("Library/Caches/Homebrew");
        std::fs::create_dir_all(cache.join("downloads")).unwrap();
        std::fs::write(
            cache.join("downloads/abc--tool--1.0.bottle.tar.gz"),
            vec![b'x'; 64],
        )
        .unwrap();
        std::fs::create_dir_all(cache.join("api")).unwrap();
        std::fs::write(cache.join("api/formula.jws.json"), "{}").unwrap();
        std::fs::create_dir_all(cache.join("Cask")).unwrap();
        let clone = cache.join("tool--git");
        std::fs::create_dir_all(clone.join(".git")).unwrap();
        std::fs::write(clone.join("README"), "source").unwrap();
        std::os::unix::fs::symlink(
            cache.join("downloads/abc--tool--1.0.bottle.tar.gz"),
            cache.join("tool--1.0"),
        )
        .unwrap();

        let findings = brew_cache_findings(&cache, &home, &mut Vec::new()).unwrap();
        let mut offered = findings
            .iter()
            .filter_map(Finding::target)
            .collect::<Vec<_>>();
        offered.sort();
        assert_eq!(
            offered,
            vec![
                cache.join("api").as_path(),
                cache.join("downloads").as_path()
            ],
            "PV caches/brew-clone-scan: the clone or an empty entry was offered"
        );
        assert!(
            findings
                .iter()
                .all(|finding| finding.authority() == TargetAuthority::BrewCacheEntry)
        );

        let plain = home.join("plain/Library/Caches/Homebrew");
        std::fs::create_dir_all(plain.join("downloads")).unwrap();
        std::fs::write(plain.join("downloads/a.tar.gz"), "x").unwrap();
        let whole = brew_cache_findings(&plain, &home.join("plain"), &mut Vec::new()).unwrap();
        assert_eq!(
            whole.iter().filter_map(Finding::target).collect::<Vec<_>>(),
            vec![plain.as_path()]
        );
        assert_eq!(whole[0].authority(), TargetAuthority::BrewCache);

        let ctx = Ctx::for_test(home.clone());
        let entry = |path: PathBuf| {
            Finding::new(
                "forged homebrew entry",
                Some(path),
                4,
                "test",
                5,
                Action::Shred,
            )
            .with_authority(TargetAuthority::BrewCacheEntry)
        };
        std::fs::create_dir_all(clone.join("src")).unwrap();
        std::fs::write(clone.join("src/lib.rs"), "source").unwrap();
        for (forged, marker) in [
            (cache.join("tool--1.0"), "PV caches/brew-entry-apply"),
            (clone.clone(), "PV caches/brew-entry-repository"),
            (clone.join("src"), "PV caches/brew-entry-direct-child"),
        ] {
            let refused = Caches.apply(&[entry(forged.clone())], &ctx).unwrap();
            assert!(
                refused.summary.items_touched == 0
                    && refused.errors.len() == 1
                    && refused.errors[0].contains("outside its authorized namespace")
                    && std::fs::symlink_metadata(&forged).is_ok()
                    && clone.join("README").exists(),
                "{marker}: {} was not refused by the entry authority: {refused:?}",
                forged.display()
            );
        }
        let removed = Caches.apply(&[entry(cache.join("api"))], &ctx).unwrap();
        assert!(removed.errors.is_empty(), "{removed:?}");
        assert!(!cache.join("api").exists() && clone.join("README").exists());
    }

    /// The const assertion above rejects empty and ASCII-whitespace evidence
    /// while compiling, so those cases never reach a test — the crate does not
    /// build at all. What is left for a test is the gap that assertion cannot
    /// see: `is_ascii_whitespace` accepts non-ASCII blanks such as U+00A0, which
    /// `str::trim` strips. That is the only case this loop can catch, and
    /// `scripts/tests/planted-violations.py` (`evidence/built-in-caches`) plants exactly
    /// it.
    #[test]
    fn every_built_in_cache_carries_evidence() {
        for entry in CACHES {
            assert!(
                !entry.evidence.trim().is_empty(),
                "PV evidence/built-in-caches: missing deletion evidence: {}",
                entry.relative
            );
        }
    }

    #[test]
    fn a_command_rebuilt_cache_says_what_brings_it_back_and_others_do_not() {
        let home = Path::new("/Users/example");
        let playwright = cache_note(&home.join("Library/Caches/ms-playwright"));
        assert!(
            playwright.ends_with("; comes back with: npx playwright install"),
            "{playwright}"
        );
        let pods = cache_note(&home.join("Library/Caches/CocoaPods"));
        assert!(pods.ends_with("; comes back with: pod install"), "{pods}");
        let other = cache_note(&home.join("Library/Caches/pip"));
        assert!(!other.contains("comes back with"), "{other}");
    }

    /// The command table can never name a cache the carve-out does not list.
    #[test]
    fn every_command_rebuilt_cache_is_a_managed_library_cache() {
        for (relative, _) in crate::safety::REBUILT_BY_COMMAND {
            assert!(
                crate::safety::MANAGED_LIBRARY_CACHES
                    .iter()
                    .any(|entry| entry.relative == *relative),
                "{relative}"
            );
        }
    }

    /// Every running uv holds a shared lock on `<cache>/.lock`, and `uv cache
    /// clean` waits for it. Removal must honour the same lock rather than move
    /// the cache out from under a `uv sync` another session is running.
    #[test]
    fn uv_cache_is_refused_while_a_uv_process_holds_its_lock() {
        let fixture = crate::ops::TestFixture::new("devtrim-uv-lock");
        let home = fixture.path().to_path_buf();
        std::fs::create_dir_all(home.join(".cache/uv/sdists-v9")).unwrap();
        let home = home.canonicalize().unwrap();
        let uv = home.join(".cache/uv");
        std::fs::write(
            uv.join("CACHEDIR.TAG"),
            "Signature: 8a477f597d28d172789f06886806bc55\n",
        )
        .unwrap();
        std::fs::write(uv.join("sdists-v9/.git"), "").unwrap();
        std::fs::write(uv.join("entry"), "cached").unwrap();
        let running_uv = std::fs::File::create(uv.join(".lock")).unwrap();
        rustix::fs::flock(&running_uv, rustix::fs::FlockOperation::LockShared).unwrap();
        let ctx = Ctx::for_test(home.clone());
        let plan = || {
            let mut findings = vec![cache_finding("uv package cache", uv.clone(), 6, 3)];
            crate::report::effective_actions(&mut findings, true);
            findings
        };

        let refused = Caches.apply(&plan(), &ctx).unwrap();

        assert_eq!(
            refused.summary.items_touched, 0,
            "PV caches/uv-lock: the uv cache was removed while a uv process held its lock"
        );
        assert!(
            refused
                .errors
                .iter()
                .any(|error| error.contains("uv is using its cache")),
            "{:?}",
            refused.errors
        );
        assert!(uv.join("entry").exists());

        // Unlock rather than just close: a child another test forks in parallel
        // shares this descriptor until it execs, and a `flock` lives as long as
        // any descriptor for it does.
        rustix::fs::flock(&running_uv, rustix::fs::FlockOperation::Unlock).unwrap();
        drop(running_uv);
        let removed = Caches.apply(&plan(), &ctx).unwrap();

        assert!(removed.errors.is_empty(), "{:?}", removed.errors);
        assert!(!uv.exists(), "with uv idle the cache must be removed");
        crate::ops::remove_test_path(home);
    }

    /// The lock is taken before the sink validates the target, so it must not
    /// follow a symlinked ancestor and create a file in the directory behind it.
    #[test]
    fn uv_lock_is_never_created_through_a_symlinked_ancestor() {
        let fixture = crate::ops::TestFixture::new("devtrim-uv-lock-link");
        let home = fixture.path().to_path_buf();
        std::fs::create_dir_all(home.join("elsewhere/uv")).unwrap();
        let home = home.canonicalize().unwrap();
        std::fs::write(home.join("elsewhere/uv/entry"), "cached").unwrap();
        std::os::unix::fs::symlink(home.join("elsewhere"), home.join(".cache")).unwrap();
        let ctx = Ctx::for_test(home.clone());
        let mut plan = vec![cache_finding(
            "uv package cache",
            home.join(".cache/uv"),
            6,
            3,
        )];
        crate::report::effective_actions(&mut plan, true);

        let outcome = Caches.apply(&plan, &ctx).unwrap();

        assert_eq!(outcome.summary.items_touched, 0);
        assert!(
            outcome
                .errors
                .iter()
                .any(|error| error.contains("symlinked ancestor")),
            "{:?}",
            outcome.errors
        );
        assert!(
            !home.join("elsewhere/uv/.lock").exists(),
            "PV caches/ancestor-lock: the lock was created through a symlinked ancestor"
        );
        assert!(home.join("elsewhere/uv/entry").exists());
        crate::ops::remove_test_path(home);
    }

    #[test]
    fn standard_authority_rejects_forged_cache_subpath() {
        let fixture = crate::ops::TestFixture::new("devtrim-cache-standard");
        let home = fixture.path().to_path_buf();
        let forged = home.join(".cache/uv/nested");
        std::fs::create_dir_all(&forged).unwrap();
        let home = home.canonicalize().unwrap();
        let forged = home.join(".cache/uv/nested");
        let sentinel = forged.join("sentinel");
        std::fs::write(&sentinel, "keep").unwrap();
        let finding = Finding::new(
            "forged built-in cache",
            Some(forged),
            4,
            "test",
            9,
            Action::Shred,
        );
        let ctx = Ctx {
            diagnostic_output: crate::safety::DiagnosticOutput::Stderr,
            ..Ctx::for_test(home.clone())
        };

        let outcome = Caches.apply(&[finding], &ctx).unwrap();

        assert_eq!(outcome.summary.items_touched, 0);
        assert_eq!(outcome.errors.len(), 1);
        assert!(sentinel.exists());
        crate::ops::remove_test_path(home);
    }

    /// Mole I-11: a running npx tool loads its packages from `_npx`, beside
    /// the store, and from nowhere npm reports as its cache root.
    #[test]
    fn the_npm_store_is_only_the_reported_roots_cacache() {
        let root = Path::new("/Users/u/.npm");
        assert!(is_npm_store(&root.join("_cacache"), root));
        assert!(
            !is_npm_store(&root.join("_npx"), root),
            "PV caches/npm-store-name: npx installs passed as npm's store"
        );
        for elsewhere in [
            "/Users/u/.npm/_npx/9420/node_modules/pkg/_cacache",
            "/Users/u/.cache/npm/_cacache",
        ] {
            assert!(
                !is_npm_store(Path::new(elsewhere), root),
                "PV caches/npm-store-root: {elsewhere} passed outside the reported root"
            );
        }
    }

    /// Mole I-11: a running `pnpm dlx` tool loads its packages from the cache,
    /// so its install folder may not pass apply whatever authority a finding
    /// claims, and neither may pnpm's cache whole.
    #[test]
    fn dlx_installs_are_refused_at_apply() {
        let fixture = crate::ops::TestFixture::new("devtrim-cache-installs");
        let home = fixture.path().to_path_buf();
        let dlx = home.join("Library/Caches/pnpm/dlx/1e5f");
        std::fs::create_dir_all(&dlx).unwrap();
        std::fs::write(dlx.join("sentinel"), "keep").unwrap();
        let home = home.canonicalize().unwrap();
        let ctx = Ctx {
            diagnostic_output: crate::safety::DiagnosticOutput::Stderr,
            ..Ctx::for_test(home.clone())
        };
        for (relative, authority, marker) in [
            (
                "Library/Caches/pnpm/dlx",
                TargetAuthority::PnpmMetadata,
                "PV caches/pnpm-metadata-name",
            ),
            (
                "Library/Caches/pnpm",
                TargetAuthority::Standard,
                "the whole pnpm cache",
            ),
        ] {
            let finding = Finding::new(
                "forged",
                Some(home.join(relative)),
                4,
                "test",
                9,
                Action::Shred,
            )
            .with_authority(authority);
            let outcome = Caches.apply(&[finding], &ctx).unwrap();
            assert_eq!(
                outcome.summary.items_touched, 0,
                "{marker}: {relative} was removed"
            );
        }
        assert!(home.join("Library/Caches/pnpm/dlx/1e5f/sentinel").exists());
        // The install-cache rule refuses the folder above on its own, so the
        // carve-out's own shape is asserted directly: a scan never considers
        // pnpm's cache as one built-in root.
        assert!(
            !is_builtin_cache_root(&home.join("Library/Caches/pnpm"), &home),
            "PV caches/pnpm-whole: pnpm's cache is a built-in root"
        );
        crate::ops::remove_test_path(home);
    }

    /// Mole I-11, at apply: whatever authority a finding claims, a target
    /// holding npm's or pnpm's cache folder, linked into it from the default
    /// spelling, is refused, and the same finding passes once the install
    /// cache lives elsewhere.
    #[test]
    fn a_target_holding_an_install_cache_is_refused_at_apply() {
        // (target, its authority, the install cache's default spelling, the
        // folder inside the target it is linked to)
        let rows = [
            (
                ".cache/node/corepack",
                TargetAuthority::Standard,
                "Library/Caches/pnpm",
                ".cache/node/corepack/pnpm",
            ),
            (
                "Library/Caches/pip",
                TargetAuthority::Standard,
                "Library/Caches/pnpm",
                "Library/Caches/pip/pnpm",
            ),
            (
                "Library/Caches/pnpm/v11/metadata",
                TargetAuthority::PnpmMetadata,
                ".npm",
                "Library/Caches/pnpm/v11/metadata/npm",
            ),
            (
                "Library/Caches/Homebrew",
                TargetAuthority::BrewCache,
                "Library/Caches/pnpm",
                "Library/Caches/Homebrew/pnpm",
            ),
            (
                "Library/Caches/Homebrew/downloads",
                TargetAuthority::BrewCacheEntry,
                ".npm",
                "Library/Caches/Homebrew/downloads/npm",
            ),
        ];
        for (index, (target, authority, install, linked)) in rows.into_iter().enumerate() {
            let fixture = crate::ops::TestFixture::new(&format!("devtrim-install-cache-{index}"));
            std::fs::create_dir_all(fixture.path()).unwrap();
            let home = fixture.path().canonicalize().unwrap();
            std::fs::create_dir_all(home.join(linked).join("dlx/1e5f")).unwrap();
            std::fs::create_dir_all(home.join("elsewhere")).unwrap();
            std::fs::create_dir_all(home.join(install).parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(home.join(linked), home.join(install)).unwrap();
            let ctx = Ctx::for_test(home.clone());
            let finding = Finding::new(
                "cache",
                Some(home.join(target)),
                4,
                "test",
                9,
                Action::Trash,
            )
            .with_authority(authority);
            let installs = InstallCaches::new(&home, None);

            let refused = authorize_cache_finding(&finding, &ctx, &installs);
            assert!(
                refused.is_err(),
                "PV caches/install-cache-apply: {target} holding {install} was authorized"
            );
            std::fs::remove_file(home.join(install)).unwrap();
            std::os::unix::fs::symlink(home.join("elsewhere"), home.join(install)).unwrap();
            assert!(
                authorize_cache_finding(&finding, &ctx, &installs).is_ok(),
                "{target} was refused with no install cache inside it"
            );
        }
    }

    /// REVIEW: once a stop is asked, a later uv finding must leave its target
    /// untouched (CLAUDE.md: "every later attempt ... leaves no record and its
    /// target untouched"). The uv lock is created before `journal::begin`.
    #[test]
    fn a_stopped_apply_creates_nothing_in_the_uv_cache() {
        let fixture = crate::ops::TestFixture::new("devtrim-uv-stop");
        let home = fixture.path().to_path_buf();
        std::fs::create_dir_all(home.join(".cache/uv/sdists-v9")).unwrap();
        let home = home.canonicalize().unwrap();
        let uv = home.join(".cache/uv");
        std::fs::write(
            uv.join("CACHEDIR.TAG"),
            "Signature: 8a477f597d28d172789f06886806bc55\n",
        )
        .unwrap();
        std::fs::write(uv.join("entry"), "cached").unwrap();
        assert!(!uv.join(".lock").exists());
        let ctx = Ctx::for_test(home.clone());
        let findings = vec![cache_finding("uv package cache", uv.clone(), 6, 3)];
        let monitor = std::sync::Arc::new(crate::journal::ApplyMonitor::new(1, 6));
        monitor.request_stop();
        let outcome =
            ctx.with_apply_monitor(monitor.clone(), || Caches.apply(&findings, &ctx).unwrap());
        assert_eq!(outcome.summary.items_touched, 0);
        assert_eq!(outcome.stopped, 1, "{:?}", outcome.errors);
        let created = uv.join(".lock").exists();
        crate::ops::remove_test_path(home);
        assert!(
            !created,
            "PV journal-stop/uv-lock: a stopped apply created <uv cache>/.lock before begin refused it"
        );
    }

    #[test]
    fn go_module_cache_inside_git_repository_is_rejected() {
        let fixture = crate::ops::TestFixture::new("devtrim-go-repo");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let home = fixture.path().canonicalize().unwrap();

        // Subdirectory inside a Git repository holding Go's `cache/download`.
        let repo = home.join("dev/myrepo");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::write(repo.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        let in_repo = repo.join("gomodcache");
        std::fs::create_dir_all(in_repo.join("cache/download")).unwrap();
        std::fs::write(in_repo.join("cache/download/mod.zip"), "zip").unwrap();

        // Repository root itself holding Go's `cache/download`.
        std::fs::create_dir_all(repo.join("cache/download")).unwrap();

        // Control: legitimate module cache outside any Git repository.
        let outside = home.join("go/pkg/mod");
        std::fs::create_dir_all(outside.join("cache/download")).unwrap();

        for rejected in [&in_repo, &repo] {
            let mut diagnostics = Vec::new();
            let scan_result =
                validate_go_module_cache(rejected.clone(), &home, Some(&mut diagnostics)).unwrap();
            assert_eq!(
                scan_result,
                None,
                "scan must reject GOMODCACHE inside Git repository: {}",
                rejected.display()
            );
            assert!(
                diagnostics.iter().any(|(level, message)| {
                    *level == "warn" && message.contains("inside a Git repository")
                }),
                "expected repository warning for {}: {diagnostics:?}",
                rejected.display()
            );
            // Apply path passes `diagnostics: None` and must also reject.
            let apply_result = validate_go_module_cache(rejected.clone(), &home, None).unwrap();
            assert_eq!(apply_result, None);
        }

        let accepted = validate_go_module_cache(outside.clone(), &home, None).unwrap();
        assert_eq!(accepted.as_deref(), Some(outside.as_path()));
        crate::ops::remove_test_path(home);
    }

    #[test]
    fn overlapping_go_and_gradle_cache_enforces_gradle_liveness_and_repo_guards() {
        let fixture = crate::ops::TestFixture::new("devtrim-go-gradle-overlap");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let home = fixture.path().canonicalize().unwrap();

        // Default ~/.gradle/caches containing both Gradle and Go layouts.
        let gradle_home = home.join(".gradle");
        let gradle_caches = gradle_home.join("caches");
        std::fs::create_dir_all(gradle_caches.join("modules-2/files-2.1")).unwrap();
        std::fs::write(gradle_caches.join("modules-2/files-2.1/x.jar"), "jar").unwrap();
        std::fs::create_dir_all(gradle_caches.join("cache/download")).unwrap();
        std::fs::write(gradle_caches.join("cache/download/x.zip"), "zip").unwrap();

        // Scan filter drops overlapping Go finding when Gradle is running.
        let go_finding = || cache_finding("Go module cache", gradle_caches.clone(), 16, 3);
        let mut running_entries = vec![go_finding()];
        let mut cached_probe = None;
        let mut unread = Vec::new();
        let mut diagnostics = Vec::new();
        filter_non_gradle_findings(
            &mut running_entries,
            &home,
            Ok(Some(&gradle_home)),
            &mut cached_probe,
            || Ok(vec![4242]),
            &mut unread,
            &mut diagnostics,
        );
        assert!(
            running_entries.is_empty(),
            "overlapping Go finding must be dropped while Gradle runs"
        );
        assert!(
            diagnostics
                .iter()
                .any(|(level, message)| *level == "info" && message.contains("Gradle is running")),
            "{diagnostics:?}"
        );

        // Scan filter also drops a Go finding aliased by a symlinked Gradle cache.
        let linked_target = home.join("go/pkg/mod");
        std::fs::create_dir_all(linked_target.join("cache/download")).unwrap();
        let linked_gradle = home.join("linked-gradle");
        std::fs::create_dir_all(&linked_gradle).unwrap();
        std::os::unix::fs::symlink(&linked_target, linked_gradle.join("caches")).unwrap();
        let mut linked_entries = vec![cache_finding("Go module cache", linked_target, 16, 3)];
        let mut linked_probe = None;
        let mut linked_unread = Vec::new();
        let mut linked_diagnostics = Vec::new();
        filter_non_gradle_findings(
            &mut linked_entries,
            &home,
            Ok(Some(&linked_gradle)),
            &mut linked_probe,
            || Ok(vec![4242]),
            &mut linked_unread,
            &mut linked_diagnostics,
        );
        assert!(
            linked_entries.is_empty(),
            "Go finding aliased by symlinked Gradle cache must be dropped while Gradle runs"
        );

        // Scan filter keeps overlapping Go finding when Gradle is idle, and
        // deduplication collapses identical Gradle + Go findings to one.
        let mut idle_entries = vec![go_finding()];
        let mut idle_probe = None;
        filter_non_gradle_findings(
            &mut idle_entries,
            &home,
            Ok(Some(&gradle_home)),
            &mut idle_probe,
            || Ok(Vec::new()),
            &mut unread,
            &mut diagnostics,
        );
        assert_eq!(idle_entries.len(), 1);
        let mut combined = vec![
            cache_finding("Gradle caches", gradle_caches.clone(), 16, 3),
            idle_entries.remove(0),
        ];
        deduplicate_findings(&mut combined);
        assert_eq!(combined.len(), 1);
        assert_eq!(combined[0].label, "Gradle caches");

        // Scan filter drops any finding overlapping a repo-nested Gradle home.
        let repo_gradle = home.join("dev/repo");
        std::fs::create_dir_all(repo_gradle.join(".git")).unwrap();
        std::fs::write(repo_gradle.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        let repo_caches = repo_gradle.join("caches");
        std::fs::create_dir_all(repo_caches.join("cache/download")).unwrap();
        let mut repo_entries = vec![cache_finding("Go module cache", repo_caches, 16, 3)];
        let mut repo_probe = None;
        let mut repo_diag = Vec::new();
        filter_non_gradle_findings(
            &mut repo_entries,
            &home,
            Ok(Some(&repo_gradle)),
            &mut repo_probe,
            || Ok(Vec::new()),
            &mut unread,
            &mut repo_diag,
        );
        assert!(
            repo_entries.is_empty(),
            "finding overlapping repo-owned Gradle home must be dropped"
        );
        assert!(
            repo_diag.iter().any(|(level, message)| {
                *level == "warn" && message.contains("inside a Git repository")
            }),
            "{repo_diag:?}"
        );

        // Unreadable Gradle home withholds target-bearing findings while
        // preserving non-target error findings (consistent with apply).
        let gradle_error = anyhow::anyhow!("cannot resolve the cache root `gradle` reports");
        let mut unreadable_entries = vec![
            go_finding(),
            not_judged("npm cache folder", &anyhow::anyhow!("npm failed")),
        ];
        let mut unreadable_probe = None;
        let mut unreadable_diag = Vec::new();
        filter_non_gradle_findings(
            &mut unreadable_entries,
            &home,
            Err(&gradle_error),
            &mut unreadable_probe,
            || Ok(Vec::new()),
            &mut unread,
            &mut unreadable_diag,
        );
        assert_eq!(unreadable_entries.len(), 1);
        assert!(unreadable_entries[0].target().is_none());
        assert!(
            unreadable_diag.iter().any(|(level, message)| {
                *level == "warn" && message.contains("cannot verify overlap with Gradle user home")
            }),
            "{unreadable_diag:?}"
        );

        // Apply authorization sets `guards.gradle = true` for ~/.gradle/caches
        // even when `cache/download` is also present.
        if std::env::var_os("GRADLE_USER_HOME").is_none() {
            let ctx = Ctx::for_test(home.clone());
            let installs = InstallCaches::new(&home, None);
            let guards = authorize_cache_finding(&combined[0], &ctx, &installs).unwrap();
            assert!(
                guards.gradle,
                "overlapping ~/.gradle/caches must require Gradle liveness at apply"
            );
        }

        crate::ops::remove_test_path(home);
    }

    #[test]
    fn parse_obsolete_extensions_accepts_only_true_single_normal_segments() {
        let raw = br#"{
            "ms-python.python-2025.1.0": true,
            "still-active-1.0.0": false,
            "string-val": "true",
            "../escape": true,
            "nested/path": true,
            "back\\slash": true,
            ".git": true,
            ".GIT": true,
            ".": true,
            "..": true,
            "": true,
            "rust-lang.rust-analyzer-0.3.1": true
        }"#;
        let parsed = parse_obsolete_extensions(raw).unwrap();
        assert_eq!(
            parsed,
            vec![
                "ms-python.python-2025.1.0".to_string(),
                "rust-lang.rust-analyzer-0.3.1".to_string()
            ]
        );
        assert!(parse_obsolete_extensions(br#"["not", "an", "object"]"#).is_err());
    }

    #[test]
    fn obsolete_extensions_respect_editor_liveness_and_recheck_manifest() {
        let home =
            std::env::temp_dir().join(format!("devtrim-obsolete-ext-{}", std::process::id()));
        crate::ops::remove_test_path(&home);
        let ext_dir = home.join(".vscode/extensions");
        let old_ext = ext_dir.join("vendor.old-1.0.0");
        let active_ext = ext_dir.join("vendor.active-2.0.0");
        std::fs::create_dir_all(&old_ext).unwrap();
        std::fs::create_dir_all(&active_ext).unwrap();
        std::fs::write(old_ext.join("bundle.js"), vec![b'x'; 8192]).unwrap();
        std::fs::write(active_ext.join("bundle.js"), vec![b'y'; 8192]).unwrap();
        std::fs::write(
            ext_dir.join(".obsolete"),
            r#"{"vendor.old-1.0.0": true, "vendor.active-2.0.0": false}"#,
        )
        .unwrap();

        // While editor runs, obsolete extensions are skipped cleanly.
        let running = scan_obsolete_extensions_with_probe(&home, |_| Ok(vec![4242]));
        assert!(running.findings.is_empty());
        assert!(
            running
                .diagnostics
                .iter()
                .any(|(_, msg)| msg.contains("VS Code is running"))
        );

        // When idle, only the `true` obsolete extension is offered.
        let idle = scan_obsolete_extensions_with_probe(&home, |_| Ok(Vec::new()));
        assert_eq!(idle.findings.len(), 1);
        assert_eq!(idle.findings[0].target(), Some(old_ext.as_path()));
        assert_eq!(
            idle.findings[0].authority(),
            TargetAuthority::ObsoleteExtension
        );

        // Apply authorization accepts the `true` entry and rejects the `false` sibling.
        assert!(
            authorize_obsolete_extension(&old_ext, &home)
                .unwrap()
                .is_some()
        );
        assert!(
            authorize_obsolete_extension(&active_ext, &home)
                .unwrap()
                .is_none()
        );

        // Probe failure surfaces as an unjudged error finding.
        let failed =
            scan_obsolete_extensions_with_probe(&home, |_| Err(anyhow::anyhow!("pgrep failed")));
        assert_eq!(failed.findings.len(), 1);
        assert!(failed.findings[0].scan_error().is_some());

        crate::ops::remove_test_path(home);
    }
}
