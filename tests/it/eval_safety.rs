//! Remaining observable refusal and continuation boundaries, through the real
//! binary in disposable homes. Native process listings are controlled inputs;
//! uv's filesystem lock is real and is held across the child invocation.

use crate::support::{
    self, Allowed, Sandbox, Tree, actionable_targets, assert_journaled, json, run, write,
};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

fn cache(sandbox: &Sandbox, relative: &str) -> PathBuf {
    let path = sandbox.path().join(relative);
    write(&path.join("payload"), "regenerable");
    path.canonicalize().unwrap()
}

fn apply(sandbox: &Sandbox, category: &str) -> std::process::Output {
    run(
        sandbox,
        &["clean", category, "--apply", "--shred", "--yolo", "--json"],
    )
}

#[cfg(target_os = "macos")]
fn retained_trash_record(path: &std::path::Path) -> String {
    use std::os::macos::fs::MetadataExt;
    let metadata = std::fs::symlink_metadata(path).unwrap();
    serde_json::json!({
        "ts": 1, "phase": "result", "op": "caches", "action": "trash",
        "target": "/former/cache", "size_bytes": 4, "status": "ok",
        "identity": {
            "dev": metadata.st_dev(), "ino": metadata.st_ino(),
            "birth_secs": metadata.st_birthtime(),
            "birth_nanos": metadata.st_birthtime_nsec()
        },
        // The entry's status time just after the move, as the sink records it.
        "trash_entry_changed": {
            "secs": metadata.st_ctime(), "nanos": metadata.st_ctime_nsec()
        }
    })
    .to_string()
        + "\n"
}

#[cfg(target_os = "macos")]
fn newer_history_records(count: usize) -> String {
    (0..count)
        .map(|index| {
            serde_json::json!({
                "id": format!("{:x}", index + 1), "ts": index + 2,
                "phase": "result", "op": "caches", "action": "shred",
                "target": "/former/unrelated-cache", "size_bytes": 1, "status": "ok"
            })
            .to_string()
                + "\n"
        })
        .collect()
}

#[cfg(target_os = "macos")]
#[test]
fn eval_trash_owned_identity_beyond_display_limit_across_retained_generations() {
    let sandbox = Sandbox::in_target("eval-trash-retained");
    let owned = cache(&sandbox, ".Trash/renamed-cache");
    let foreign = cache(&sandbox, ".Trash/foreign-cache");
    write(
        &sandbox.journal().with_extension("jsonl.3"),
        &retained_trash_record(&owned),
    );
    for generation in 0..3 {
        let journal = if generation == 0 {
            sandbox.journal()
        } else {
            sandbox
                .journal()
                .with_extension(format!("jsonl.{generation}"))
        };
        write(&journal, &newer_history_records(400));
    }
    let pristine = Tree::snapshot(sandbox.path());
    let preview = run(&sandbox, &["trash-empty", "--only-devtrim", "--json"]);
    assert!(preview.status.success(), "{}", json(&preview));
    assert_eq!(
        actionable_targets(&json(&preview)),
        [owned],
        "PV eval/trash-retained-owned: every retained generation must identify owned Trash beyond 1000 newer results"
    );
    assert!(foreign.exists());
    for (arguments, expected) in [
        (vec!["history", "--json"], 20),
        (vec!["history", "--limit", "1000", "--json"], 1000),
    ] {
        let output = run(&sandbox, &arguments);
        assert!(output.status.success(), "{}", json(&output));
        assert_eq!(json(&output)["entries"].as_array().unwrap().len(), expected);
    }
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed::default(),
        "eval/trash-retained-preview",
    );
}

#[cfg(target_os = "macos")]
#[test]
fn eval_trash_malformed_retained_record_beyond_display_limit_refuses_everything() {
    let sandbox = Sandbox::in_target("eval-trash-retained-malformed");
    let owned = cache(&sandbox, ".Trash/recent-owned-cache");
    write(&sandbox.journal(), &retained_trash_record(&owned));
    write(
        &sandbox.journal().with_extension("jsonl.1"),
        &newer_history_records(1100),
    );
    let oldest = sandbox.journal().with_extension("jsonl.3");
    write(&oldest, "malformed retained ownership record\n");
    let pristine = Tree::snapshot(sandbox.path());
    let preview = run(&sandbox, &["trash-empty", "--only-devtrim", "--json"]);
    assert!(
        !preview.status.success(),
        "PV eval/trash-retained-malformed: malformed older retained history must refuse the whole ownership selection"
    );
    assert!(actionable_targets(&json(&preview)).is_empty());
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed::default(),
        "eval/trash-malformed-unchanged",
    );
    // The ordinary display intentionally reads only its newest tail.
    let display = run(&sandbox, &["history", "--limit", "1", "--json"]);
    assert!(display.status.success(), "{}", json(&display));
    write(&oldest, &newer_history_records(1));
    let control = run(&sandbox, &["trash-empty", "--only-devtrim", "--json"]);
    assert!(control.status.success(), "{}", json(&control));
    assert_eq!(actionable_targets(&json(&control)), [owned]);
}

#[cfg(target_os = "macos")]
#[test]
fn eval_trash_retained_snapshot_over_resource_budget_refuses_everything() {
    let sandbox = Sandbox::in_target("eval-trash-retained-budget");
    let owned = cache(&sandbox, ".Trash/recent-owned-cache");
    write(&sandbox.journal(), &retained_trash_record(&owned));
    write(
        &sandbox.journal().with_extension("jsonl.1"),
        &newer_history_records(1100),
    );
    let oldest = sandbox.journal().with_extension("jsonl.3");
    write(&oldest, "");
    // Sparse: prove resource refusal without allocating a large test corpus.
    std::fs::OpenOptions::new()
        .write(true)
        .open(&oldest)
        .unwrap()
        .set_len(50 * 1024 * 1024)
        .unwrap();
    let output = run(&sandbox, &["trash-empty", "--only-devtrim", "--json"]);
    assert!(
        !output.status.success(),
        "PV eval/trash-retained-budget: an oversized retained snapshot must refuse all ownership selection"
    );
    assert!(
        json(&output)["errors"].to_string().contains("bounded"),
        "PV eval/trash-retained-budget: the whole snapshot must be refused by its resource bound before line parsing"
    );
    assert!(actionable_targets(&json(&output)).is_empty());
    write(&oldest, &newer_history_records(1));
    let control = run(&sandbox, &["trash-empty", "--only-devtrim", "--json"]);
    assert!(control.status.success(), "{}", json(&control));
    assert_eq!(actionable_targets(&json(&control)), [owned]);
}

#[test]
fn eval_busy_uv_cache_is_kept_while_later_caches_are_removed() {
    let sandbox = Sandbox::in_target("eval-uv-lock");
    let uv = cache(&sandbox, ".cache/uv");
    let node = cache(&sandbox, ".cache/node/corepack");
    let lock = std::fs::File::create(uv.join(".lock")).unwrap();
    rustix::fs::flock(&lock, rustix::fs::FlockOperation::LockShared).unwrap();
    let pristine = Tree::snapshot(sandbox.path());
    let preview = run(&sandbox, &["clean", "caches", "--shred", "--json"]);
    assert!(preview.status.success(), "{}", json(&preview));
    assert_eq!(
        actionable_targets(&json(&preview)),
        [node.clone(), uv.clone()]
    );
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed::default(),
        "uv preview",
    );

    let result = apply(&sandbox, "caches");
    assert!(
        uv.join("payload").exists(),
        "PV eval/uv-busy: a held uv cache lock was ignored"
    );
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed {
            removed: vec![node.clone()],
            scratch: vec![sandbox.journal().parent().unwrap().to_path_buf()],
        },
        "PV eval/caches-continue",
    );
    let document = json(&result);
    assert!(!result.status.success(), "{document}");
    assert_eq!(
        document["errors"].as_array().unwrap().len(),
        1,
        "{document}"
    );
    assert_journaled(&sandbox, "caches", "shred", &[node]);

    // The exact cache that was refused becomes removable after releasing the
    // real lock; this also proves the fixture reached uv's locking boundary.
    rustix::fs::flock(&lock, rustix::fs::FlockOperation::Unlock).unwrap();
    drop(lock);
    let before = Tree::snapshot(sandbox.path());
    let result = apply(&sandbox, "caches");
    assert!(result.status.success(), "{}", json(&result));
    before.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed {
            removed: vec![uv],
            scratch: vec![sandbox.journal().parent().unwrap().to_path_buf()],
        },
        "uv unlocked control",
    );
}

/// `GRADLE_USER_HOME` alone never makes a folder a Gradle cache: one pointed
/// inside a Git repository offers nothing, and a Gradle home whose folders lack
/// Gradle's layout offers nothing either. The control is the same folders
/// with Gradle's layout under `~/.gradle`.
#[test]
fn eval_gradle_caches_need_gradle_and_no_repository() {
    let sandbox = Sandbox::in_target("eval-gradle-authority");
    let home = sandbox.path().canonicalize().unwrap();
    let app = home.join("dev/app");
    write(&app.join(".git/HEAD"), "ref: refs/heads/main\n");
    for folder in [app.join("caches"), home.join(".gradle/caches")] {
        write(&folder.join("modules-2/files-2.1/x.jar"), "module");
    }
    let lookalike = home.join("look/caches");
    write(
        &lookalike.join("notes.txt"),
        "a folder that only shares the name",
    );
    let with_gradle_home = |gradle: Option<&Path>, args: &[&str]| {
        let mut command = support::devtrim(&sandbox);
        command.args(args).env("HOME", &home);
        if let Some(gradle) = gradle {
            command.env("GRADLE_USER_HOME", gradle);
        }
        command.output().unwrap()
    };
    let control = json(&with_gradle_home(None, &["clean", "caches", "--json"]));
    assert_eq!(
        actionable_targets(&control),
        vec![home.join(".gradle/caches")],
        "{control}"
    );
    for gradle in [app.as_path(), lookalike.parent().unwrap()] {
        let pristine = Tree::snapshot(&home);
        let preview = json(&with_gradle_home(
            Some(gradle),
            &["clean", "caches", "--json"],
        ));
        let apply = json(&with_gradle_home(
            Some(gradle),
            &["clean", "caches", "--apply", "--shred", "--yolo", "--json"],
        ));
        assert_eq!(
            actionable_targets(&preview),
            Vec::<PathBuf>::new(),
            "PV eval/gradle-authority: {} was offered on GRADLE_USER_HOME alone: {preview}",
            gradle.display()
        );
        pristine.assert_only(
            &Tree::snapshot(&home),
            &Allowed {
                removed: Vec::new(),
                scratch: vec![home.join(".local/state/devtrim")],
            },
            &format!("gradle authority {apply}"),
        );
    }
}

/// Mole I-11: npm's and pnpm's caches hold installs a running tool loads, so
/// neither `go env GOMODCACHE` nor `GRADLE_USER_HOME` pointing into them makes
/// a cache there, even with Go's or Gradle's layout planted. The control is
/// the same layouts in their default homes.
#[test]
fn eval_no_other_owner_claims_npm_or_pnpm_installs() {
    let sandbox = Sandbox::in_target("eval-install-cache-owners");
    let home = sandbox.path().canonicalize().unwrap();
    // Inside an install cache, in either case, or holding one (`.cache` holds
    // npm's `.cache/npm`). npm's folder is created as `.NPM`, so only the
    // volume, not the spelling, says `.npm` is the same folder.
    let installs = [
        ".NPM/_npx",
        ".npm/_npx",
        "Library/Caches/pnpm",
        "Library/Caches/pnpm/dlx",
        ".cache",
    ];
    write(&home.join(".cache/npm/_npx/9420/sentinel"), "install");
    for relative in installs.iter().copied().chain(["go/pkg/mod"]) {
        write(&home.join(relative).join("cache/download/x.zip"), "module");
    }
    for relative in installs.iter().copied().chain([".gradle"]) {
        write(
            &home.join(relative).join("caches/modules-2/x.jar"),
            "module",
        );
    }
    let run_with = |go_root: &str, gradle: Option<&Path>, args: &[&str]| {
        sandbox.script(
            "go",
            &format!(
                "[ \"${{GOTOOLCHAIN:-}}\" = local ] || exit 3\nprintf '%s\\n' \"$HOME/{go_root}\""
            ),
        );
        let mut command = support::devtrim(&sandbox);
        command.args(args).env("HOME", &home);
        if let Some(gradle) = gradle {
            command.env("GRADLE_USER_HOME", gradle);
        }
        command.output().unwrap()
    };
    let control = json(&run_with(
        "go/pkg/mod",
        None,
        &["clean", "caches", "--json"],
    ));
    assert_eq!(
        actionable_targets(&control),
        vec![home.join(".gradle/caches"), home.join("go/pkg/mod")],
        "{control}"
    );
    for relative in installs {
        let install = home.join(relative);
        let pristine = Tree::snapshot(&home);
        let preview = json(&run_with(relative, None, &["clean", "caches", "--json"]));
        assert_eq!(
            actionable_targets(&preview),
            vec![home.join(".gradle/caches")],
            "PV eval/go-install-cache: GOMODCACHE {relative} was offered: {preview}"
        );
        let preview = json(&run_with(
            "go/pkg/mod",
            Some(&install),
            &["clean", "caches", "--json"],
        ));
        // `.cache/caches` holds no install cache: only a Gradle home inside
        // one keeps Gradle's caches out.
        let mut expected = vec![home.join("go/pkg/mod")];
        if relative == ".cache" {
            expected.insert(0, home.join(".cache/caches"));
        }
        assert_eq!(
            actionable_targets(&preview),
            expected,
            "PV eval/gradle-install-cache: GRADLE_USER_HOME {relative} was offered: {preview}"
        );
        let apply = json(&run_with(
            relative,
            Some(&install),
            &["clean", "caches", "--apply", "--shred", "--yolo", "--json"],
        ));
        let removed: Vec<PathBuf> = [".gradle/caches", "go/pkg/mod", ".cache/caches"]
            .iter()
            .map(|default| home.join(default))
            .filter(|default| !default.exists())
            .collect();
        pristine.assert_only(
            &Tree::snapshot(&home),
            &Allowed {
                removed: removed.clone(),
                scratch: vec![home.join(".local/state/devtrim"), sandbox.bin()],
            },
            &format!("install cache owners {apply}"),
        );
        for default in removed {
            write(&default.join("modules-2/restored"), "module");
        }
    }
}

/// An install cache linked into another owner's folder is still held by it:
/// `~/.npm` linked into the Go module cache, or pnpm's cache linked into
/// Gradle's, keeps that whole owner's cache from being offered or removed.
#[test]
fn eval_a_linked_install_cache_keeps_its_holder() {
    let sandbox = Sandbox::in_target("eval-linked-install-cache");
    let home = sandbox.path().canonicalize().unwrap();
    write(&home.join("go/pkg/mod/cache/download/x.zip"), "module");
    write(&home.join("go/pkg/mod/npm/_npx/9420/sentinel"), "install");
    write(&home.join(".gradle/caches/modules-2/x.jar"), "module");
    write(
        &home.join(".gradle/caches/pnpm/dlx/1e5f/sentinel"),
        "install",
    );
    std::fs::create_dir_all(home.join("Library/Caches")).unwrap();
    std::os::unix::fs::symlink(home.join("go/pkg/mod/npm"), home.join(".npm")).unwrap();
    std::os::unix::fs::symlink(
        home.join(".gradle/caches/pnpm"),
        home.join("Library/Caches/pnpm"),
    )
    .unwrap();
    sandbox.script(
        "go",
        "[ \"${GOTOOLCHAIN:-}\" = local ] || exit 3\nprintf '%s\\n' \"$HOME/go/pkg/mod\"",
    );
    let pristine = Tree::snapshot(&home);
    let preview = json(&run(&sandbox, &["clean", "caches", "--json"]));
    assert_eq!(
        actionable_targets(&preview),
        Vec::<PathBuf>::new(),
        "PV eval/install-cache-link: a cache holding a linked install cache was offered: {preview}"
    );
    let applied = json(&run(
        &sandbox,
        &["clean", "caches", "--apply", "--shred", "--yolo", "--json"],
    ));
    pristine.assert_only(
        &Tree::snapshot(&home),
        &Allowed {
            removed: Vec::new(),
            scratch: vec![home.join(".local/state/devtrim")],
        },
        &format!("linked install cache {applied}"),
    );
}

/// How a row's control puts its install cache out of the victim's reach.
#[derive(Clone, Copy)]
enum Away {
    /// The linked default spelling points at a folder outside the victim.
    Relink,
    /// `XDG_CACHE_HOME` is unset, so pnpm's cache is its macOS default.
    NoXdg,
    /// `npm` is absent, so nothing reports npm's configured cache.
    NoNpm,
}

/// Mole I-11 for every caches authority: no cache — built-in, library, npm's
/// store, pnpm's metadata, Homebrew's or Go's — that holds npm's or pnpm's
/// cache folder is offered or removed, whether that folder is linked there,
/// is where `npm config get cache` reports, or is `$XDG_CACHE_HOME/pnpm`.
/// Each row's control moves the install cache away and the victim is offered.
#[test]
fn eval_no_cache_holds_an_install_cache() {
    struct Row {
        name: &'static str,
        files: &'static [&'static str],
        link: Option<(&'static str, &'static str)>,
        stubs: &'static [(&'static str, &'static str)],
        xdg: bool,
        victim: &'static str,
        away: Away,
    }
    let rows = [
        Row {
            name: "corepack",
            files: &[".cache/node/corepack/pnpm/dlx/1e5f/sentinel"],
            link: Some(("Library/Caches/pnpm", ".cache/node/corepack/pnpm")),
            stubs: &[],
            xdg: false,
            victim: ".cache/node/corepack",
            away: Away::Relink,
        },
        Row {
            name: "npm-store",
            files: &[
                ".npm/_cacache/index",
                ".npm/_cacache/pnpm/dlx/1e5f/sentinel",
            ],
            link: Some(("Library/Caches/pnpm", ".npm/_cacache/pnpm")),
            stubs: &[("npm", ".npm")],
            xdg: false,
            victim: ".npm/_cacache",
            away: Away::Relink,
        },
        Row {
            name: "pnpm-metadata",
            files: &["Library/Caches/pnpm/v11/metadata/npm/_npx/9420/sentinel"],
            link: Some((".npm", "Library/Caches/pnpm/v11/metadata/npm")),
            stubs: &[],
            xdg: false,
            victim: "Library/Caches/pnpm/v11/metadata",
            away: Away::Relink,
        },
        Row {
            name: "homebrew",
            files: &[
                "Library/Caches/Homebrew/downloads/x.tar.gz",
                "Library/Caches/Homebrew/pnpm/dlx/1e5f/sentinel",
            ],
            link: Some(("Library/Caches/pnpm", "Library/Caches/Homebrew/pnpm")),
            stubs: &[("brew", "Library/Caches/Homebrew")],
            xdg: false,
            victim: "Library/Caches/Homebrew",
            away: Away::Relink,
        },
        Row {
            name: "pip",
            files: &["Library/Caches/pip/pnpm/dlx/1e5f/sentinel"],
            link: Some(("Library/Caches/pnpm", "Library/Caches/pip/pnpm")),
            stubs: &[],
            xdg: false,
            victim: "Library/Caches/pip",
            away: Away::Relink,
        },
        Row {
            name: "xdg-pnpm",
            files: &[
                ".cache/cache/download/x.zip",
                ".cache/pnpm/dlx/1e5f/sentinel",
            ],
            link: None,
            stubs: &[("go", ".cache")],
            xdg: true,
            victim: ".cache",
            away: Away::NoXdg,
        },
        Row {
            name: "npm-reported",
            files: &[
                "go/pkg/mod/cache/download/x.zip",
                "go/pkg/mod/npmcache/_npx/9420/sentinel",
            ],
            link: None,
            stubs: &[("go", "go/pkg/mod"), ("npm", "go/pkg/mod/npmcache")],
            xdg: false,
            victim: "go/pkg/mod",
            away: Away::NoNpm,
        },
    ];
    for row in rows {
        let sandbox = Sandbox::in_target(&format!("eval-install-cache-{}", row.name));
        let home = sandbox.path().canonicalize().unwrap();
        for file in row.files {
            write(&home.join(file), "install or cache");
        }
        std::fs::create_dir_all(home.join("elsewhere")).unwrap();
        if let Some((install, linked)) = row.link {
            std::fs::create_dir_all(home.join(install).parent().unwrap()).unwrap();
            symlink(home.join(linked), home.join(install)).unwrap();
        }
        for (program, root) in row.stubs {
            sandbox.script(program, &format!("printf '%s\\n' \"$HOME/{root}\""));
        }
        let devtrim = |xdg: bool, args: &[&str]| {
            let mut command = support::devtrim(&sandbox);
            command.args(args).env("HOME", &home);
            if xdg {
                command.env("XDG_CACHE_HOME", home.join(".cache"));
            }
            json(&command.output().unwrap())
        };
        let victim = home.join(row.victim);
        let pristine = Tree::snapshot(&home);
        let preview = devtrim(row.xdg, &["clean", "caches", "--json"]);
        assert!(
            !actionable_targets(&preview).contains(&victim),
            "PV eval/holds-install-cache: {}: {} was offered: {preview}",
            row.name,
            row.victim
        );
        let applied = devtrim(
            row.xdg,
            &["clean", "caches", "--apply", "--shred", "--yolo", "--json"],
        );
        pristine.assert_only(
            &Tree::snapshot(&home),
            &Allowed {
                removed: actionable_targets(&preview),
                scratch: vec![home.join(".local/state/devtrim")],
            },
            &format!("{}: {applied}", row.name),
        );
        for file in row.files.iter().filter(|file| file.ends_with("sentinel")) {
            assert!(home.join(file).exists(), "{}: {file} was removed", row.name);
        }

        let xdg = match row.away {
            Away::Relink => {
                let (install, _) = row.link.unwrap();
                std::fs::remove_file(home.join(install)).unwrap();
                symlink(home.join("elsewhere"), home.join(install)).unwrap();
                row.xdg
            }
            Away::NoXdg => false,
            Away::NoNpm => {
                std::fs::remove_file(sandbox.bin().join("npm")).unwrap();
                row.xdg
            }
        };
        let control = devtrim(xdg, &["clean", "caches", "--json"]);
        assert!(
            actionable_targets(&control).contains(&victim),
            "PV eval/owned-install-cache: {}: control did not offer {}: {control}",
            row.name,
            row.victim
        );
    }
}

/// An owner command that fails withholds only its own cache: a broken `npm`
/// or `brew` (a stale version-manager shim) is one error finding each, the
/// run exits nonzero, and every other cache is still offered and removed.
#[test]
fn eval_a_failing_owner_command_withholds_only_its_cache() {
    let sandbox = Sandbox::in_target("eval-owner-command-fails");
    let other = cache(&sandbox, ".cache/gh");
    for program in ["npm", "brew"] {
        sandbox.script(program, "echo \"$0: broken shim\" >&2\nexit 1");
    }
    let preview = run(&sandbox, &["clean", "caches", "--json"]);
    let document = json(&preview);
    assert!(!preview.status.success(), "{document}");
    assert_eq!(
        actionable_targets(&document),
        vec![other.clone()],
        "{document}"
    );
    let text = document.to_string();
    for subject in ["npm cache folder", "Homebrew cache"] {
        assert!(
            text.contains(&format!("cannot judge the {subject}")),
            "{document}"
        );
    }
    let applied = apply(&sandbox, "caches");
    assert!(!other.exists(), "{}", json(&applied));
}

/// The default Gradle user home is resolved like `GRADLE_USER_HOME`: a
/// `~/.gradle` linked to a folder inside the home folder offers its real
/// caches, which apply then removes; one linked outside the home folder
/// offers nothing and says why, instead of previewing a target apply refuses.
#[test]
fn eval_a_linked_default_gradle_home_is_resolved() {
    let sandbox = Sandbox::in_target("eval-gradle-linked");
    let outside = Sandbox::in_target("eval-gradle-linked-outside");
    let home = sandbox.path().canonicalize().unwrap();
    let inside = home.join("dotfiles/gradle");
    let foreign = outside.path().canonicalize().unwrap().join("gradle");
    for gradle in [&inside, &foreign] {
        write(&gradle.join("caches/modules-2/files-2.1/x.jar"), "module");
    }
    let link = home.join(".gradle");
    let caches = |args: &[&str]| {
        support::devtrim(&sandbox)
            .args(args)
            .env("HOME", &home)
            .output()
            .unwrap()
    };

    symlink(&foreign, &link).unwrap();
    let pristine = Tree::snapshot(outside.path());
    let preview = caches(&["clean", "caches", "--json"]);
    assert_eq!(
        actionable_targets(&json(&preview)),
        Vec::<PathBuf>::new(),
        "a Gradle home linked outside the home folder was offered"
    );
    let stderr = String::from_utf8_lossy(&preview.stderr);
    assert!(stderr.contains("Gradle user home"), "{stderr}");
    caches(&["clean", "caches", "--apply", "--shred", "--yolo", "--json"]);
    pristine.assert_only(
        &Tree::snapshot(outside.path()),
        &Allowed {
            removed: Vec::new(),
            scratch: Vec::new(),
        },
        "linked-outside gradle apply",
    );

    std::fs::remove_file(&link).unwrap();
    symlink(&inside, &link).unwrap();
    let preview = json(&caches(&["clean", "caches", "--json"]));
    assert_eq!(
        actionable_targets(&preview),
        vec![inside.join("caches")],
        "{preview}"
    );
    let apply = caches(&["clean", "caches", "--apply", "--shred", "--yolo", "--json"]);
    assert!(apply.status.success(), "{}", json(&apply));
    assert!(!inside.join("caches").exists(), "{}", json(&apply));
}

/// Gradle locks its caches only among its own processes, so they are kept
/// while any Gradle process runs: left out of a preview taken then, and refused
/// at apply when Gradle starts after the preview. The other caches still go.
#[test]
fn eval_gradle_caches_are_kept_while_gradle_runs() {
    let sandbox = Sandbox::in_target("eval-gradle-running");
    let gradle = cache(&sandbox, ".gradle/caches");
    write(&gradle.join("modules-2/files-2.1/x.jar"), "module");
    let other = cache(&sandbox, ".cache/gh");
    // Since Gradle 8.14 its wrapper is started as a jar and names no class. Its
    // script passes the property; whoever starts the jar without it does not.
    for arguments in [
        ["org.gradle.launcher.daemon.bootstrap.GradleDaemon", "9.1"].as_slice(),
        &["-Dorg.gradle.appname=gradle", "-jar", "gradle-cli-main.jar"],
        &["-jar", "gradle/wrapper/gradle-wrapper.jar", "build"],
        &["-jar", "gradle/wrapper/Gradle-Wrapper.jar", "build"],
    ] {
        let _gradle = sandbox.java(arguments);
        let preview = run(&sandbox, &["clean", "caches", "--shred", "--json"]);
        assert_eq!(
            actionable_targets(&json(&preview)),
            std::slice::from_ref(&other),
            "PV eval/gradle-running-scan: Gradle's caches were offered while it runs as {arguments:?}"
        );
        assert!(preview.status.success(), "{}", json(&preview));
    }

    // A Wrapper under another name is told by the class its jar holds. A jar
    // that cannot be read says nothing, and one that a container starts is not
    // on this Mac.
    let project = sandbox.path().join("dev/app");
    let class = "PK org/gradle/wrapper/GradleWrapperMain.class PK";
    write(&project.join("tools/build.jar"), class);
    write(&project.join("tools/server.jar"), "PK app/Server.class PK");
    let pipe = std::process::Command::new("/usr/bin/mkfifo")
        .arg(project.join("tools/pipe.jar"))
        .status();
    assert!(pipe.unwrap().success());
    symlink("tools/build.jar", project.join("linked.jar")).unwrap();
    let kept = vec![other.clone()];
    let both = vec![other.clone(), gradle.clone()];
    for (program, jar, offered, judged) in [
        ("java", "tools/build.jar", &kept, true),
        ("java", "linked.jar", &kept, true),
        ("java", "tools/server.jar", &both, true),
        ("java", "tools/pipe.jar", &kept, false),
        ("java", "tools/removed.jar", &kept, false),
        ("docker", "/app/server.jar", &both, true),
    ] {
        let mut tool = sandbox.tool(program, std::path::Path::new("/bin/cat"));
        tool.current_dir(&project).args(["-", "-jar", jar]);
        let _tool = support::StandIn::start(&mut tool);
        let preview = run(&sandbox, &["clean", "caches", "--shred", "--json"]);
        let document = json(&preview);
        assert_eq!(
            (&actionable_targets(&document), preview.status.success()),
            (offered, judged),
            "PV eval/gradle-renamed: {program} {jar}: {document}"
        );
    }

    // D-48: `-jar` after a main class is an application argument, not a JVM launch flag.
    let mut app_flag = sandbox.tool("java", std::path::Path::new("/bin/cat"));
    app_flag
        .current_dir(&project)
        .args(["-", "app.Main", "-jar", "tools/removed.jar"]);
    let _app_flag = support::StandIn::start(&mut app_flag);
    let preview = run(&sandbox, &["clean", "caches", "--shred", "--json"]);
    let document = json(&preview);
    assert_eq!(
        (&actionable_targets(&document), preview.status.success()),
        (&both, true),
        "D-48: java app.Main -jar tools/removed.jar must not fail Gradle probe: {document}"
    );
    drop(_app_flag);

    let pristine = Tree::snapshot(sandbox.path());
    let mut session =
        support::Interactive::at_confirmation(&sandbox, &["clean", "caches", "--apply", "--shred"]);
    // Gradle starts after the preview, before consent.
    let _gradle = sandbox.java(&["org.gradle.launcher.GradleMain"]);
    session.send("0");
    let (status, output) = session.finish();
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed {
            removed: vec![other],
            scratch: vec![
                sandbox.tools(),
                sandbox.journal().parent().unwrap().to_path_buf(),
            ],
        },
        "PV eval/gradle-running-apply",
    );
    assert!(gradle.join("payload").exists());
    assert!(
        !status.success(),
        "the refusal must fail the run:\n{output}"
    );
    assert!(output.contains("while Gradle is running"), "{output}");
}

/// A Gradle probe that fails names itself in the error, withholds only
/// Gradle's caches, and fails the run; the caches beside it are still offered.
#[test]
fn eval_a_failed_gradle_probe_names_itself() {
    let sandbox = Sandbox::in_target("eval-gradle-probe-failed");
    let gradle = cache(&sandbox, ".gradle/caches");
    write(&gradle.join("modules-2/files-2.1/x.jar"), "module");
    let other = cache(&sandbox, ".cache/gh");
    let preview = support::run_blind(&sandbox, &["clean", "caches", "--json"]);
    let document = json(&preview);
    assert_eq!(actionable_targets(&document), std::slice::from_ref(&other));
    assert!(
        document
            .to_string()
            .contains("cannot tell whether Gradle is running"),
        "{document}"
    );
    assert!(!preview.status.success(), "{document}");
}

/// Makes one folder read-only, as Go makes its module cache, and on drop
/// makes every folder under `root` writable again, wherever a failed removal
/// left it, so the sandbox can still be removed.
struct ReadOnly {
    root: PathBuf,
}

impl ReadOnly {
    fn new(folder: &std::path::Path, root: PathBuf) -> Self {
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o555)).unwrap();
        Self { root }
    }
}

impl Drop for ReadOnly {
    fn drop(&mut self) {
        fn writable(folder: &std::path::Path) {
            std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o755)).ok();
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    writable(&entry.path());
                }
            }
        }
        writable(&self.root);
    }
}

/// Go keeps its module cache read-only. A permanent removal would stop inside
/// the first read-only folder and leave a half-removed cache, so it is refused
/// before anything changes; the caches beside it are still removed.
#[test]
fn eval_a_read_only_go_module_cache_is_refused_whole_for_permanent_removal() {
    let sandbox = Sandbox::in_target("eval-go-read-only");
    sandbox.script("go", "printf '%s\\n' \"$HOME/go/pkg/mod\"");
    let modules = sandbox.path().join("go/pkg/mod");
    let module = modules.join("example.com/m@v1.0.0");
    write(&module.join("go.mod"), "module example.com/m\n");
    write(
        &modules.join("cache/download/example.com/m/@v/v1.0.0.zip"),
        "zip",
    );
    let modules = modules.canonicalize().unwrap();
    let other = cache(&sandbox, ".cache/gh");
    let _read_only = ReadOnly::new(&module, sandbox.path().join("go"));
    let preview = run(&sandbox, &["clean", "caches", "--shred", "--json"]);
    assert_eq!(
        actionable_targets(&json(&preview)),
        [other.clone(), modules.clone()]
    );
    let pristine = Tree::snapshot(sandbox.path());

    let result = apply(&sandbox, "caches");
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed {
            removed: vec![other],
            scratch: vec![sandbox.journal().parent().unwrap().to_path_buf()],
        },
        "PV eval/go-read-only",
    );
    let document = json(&result);
    assert!(!result.status.success(), "{document}");
    assert!(document.to_string().contains("not writable"), "{document}");
}

/// `go env GOMODCACHE` is trusted only for a folder inside the home holding
/// Go's own download cache, so a `go` that answers with a project folder offers
/// nothing from it.
#[test]
fn eval_a_folder_without_go_layout_is_never_a_module_cache() {
    let sandbox = Sandbox::in_target("eval-go-namespace");
    sandbox.script("go", "printf '%s\\n' \"$HOME/dev/project\"");
    write(
        &sandbox.path().join("dev/project/main.go"),
        "package main\n",
    );
    let other = cache(&sandbox, ".cache/gh");
    let preview = run(&sandbox, &["clean", "caches", "--shred", "--json"]);
    assert_eq!(
        actionable_targets(&json(&preview)),
        [other],
        "PV eval/go-namespace: a folder without Go's layout was offered"
    );
    assert!(preview.status.success(), "{}", json(&preview));
}

#[test]
fn eval_agents_continues_after_a_cache_holding_a_repository_is_refused() {
    let sandbox = Sandbox::in_target("eval-agents-continue");
    let refused = cache(&sandbox, ".claude/cache");
    write(&refused.join("nested/.git/HEAD"), "ref: refs/heads/main\n");
    let eligible = cache(&sandbox, ".codex/cache");
    let pristine = Tree::snapshot(sandbox.path());
    let preview = run(&sandbox, &["clean", "agents", "--shred", "--json"]);
    assert!(preview.status.success(), "{}", json(&preview));
    assert_eq!(
        actionable_targets(&json(&preview)),
        [refused.clone(), eligible.clone()]
    );
    let result = apply(&sandbox, "agents");
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed {
            removed: vec![eligible],
            scratch: vec![sandbox.journal().parent().unwrap().to_path_buf()],
        },
        "PV eval/agents-continue",
    );
    let document = json(&result);
    assert!(!result.status.success(), "{document}");
    assert_eq!(
        document["errors"].as_array().unwrap().len(),
        1,
        "{document}"
    );
    let records = support::journal_lines(&sandbox);
    assert_eq!(
        records.len(),
        4,
        "each attempt must have its result: {records:?}"
    );
    assert_eq!(records[0].target.as_deref(), refused.to_str());
    assert_eq!(records[0].phase, "attempt");
    assert_eq!(records[1].id, records[0].id);
    assert_eq!(records[1].status.as_deref(), Some("error"));
    assert_eq!(records[2].phase, "attempt");
    assert_eq!(records[3].id, records[2].id);
    assert_eq!(records[3].status.as_deref(), Some("ok"));
}

#[test]
fn eval_a_symlinked_journal_refuses_apply_without_touching_its_destination() {
    for link_parent in [false, true] {
        let sandbox = Sandbox::in_target("eval-journal-link");
        let target = cache(&sandbox, ".cache/node/corepack");
        let outside = sandbox.path().join("outside");
        write(&outside.join("journal.jsonl"), "keep\n");
        let journal = sandbox.journal();
        if link_parent {
            std::fs::create_dir_all(journal.parent().unwrap().parent().unwrap()).unwrap();
            symlink(&outside, journal.parent().unwrap()).unwrap();
        } else {
            std::fs::create_dir_all(journal.parent().unwrap()).unwrap();
            std::fs::set_permissions(
                journal.parent().unwrap(),
                std::fs::Permissions::from_mode(0o700),
            )
            .unwrap();
            symlink(outside.join("journal.jsonl"), &journal).unwrap();
        }
        let pristine = Tree::snapshot(sandbox.path());
        let preview = run(&sandbox, &["clean", "caches", "--shred", "--json"]);
        assert!(preview.status.success(), "{}", json(&preview));
        assert_eq!(actionable_targets(&json(&preview)), [target]);
        let result = apply(&sandbox, "caches");
        pristine.assert_only(
            &Tree::snapshot(sandbox.path()),
            &Allowed {
                scratch: vec![journal.with_file_name("journal.lock")],
                ..Allowed::default()
            },
            "PV eval/journal-symlink",
        );
        assert!(!result.status.success(), "{}", json(&result));
        assert!(!json(&result)["errors"].as_array().unwrap().is_empty());
    }
    let sandbox = Sandbox::in_target("eval-journal-link-control");
    let target = cache(&sandbox, ".cache/node/corepack");
    let result = apply(&sandbox, "caches");
    assert!(result.status.success(), "{}", json(&result));
    assert!(!target.exists());
    assert_journaled(&sandbox, "caches", "shred", &[target]);
}

/// A journal that cannot be opened refuses the apply before it starts, so the
/// document says nothing was applied: `applied` is false, no summary claims
/// zero work done, and the target is still there. The control is the same
/// plan with a writable journal.
#[test]
fn eval_an_unwritable_journal_refuses_before_the_apply_starts() {
    let sandbox = Sandbox::in_target("eval-journal-unwritable");
    let target = cache(&sandbox, ".cache/node/corepack");
    std::fs::create_dir_all(sandbox.journal()).unwrap();
    std::fs::set_permissions(
        sandbox.journal().parent().unwrap(),
        std::fs::Permissions::from_mode(0o700),
    )
    .unwrap();
    let pristine = Tree::snapshot(sandbox.path());

    let result = apply(&sandbox, "caches");
    let document = json(&result);
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed {
            scratch: vec![sandbox.journal().with_file_name("journal.lock")],
            ..Allowed::default()
        },
        "eval/journal-unwritable",
    );
    assert!(target.exists());
    assert!(!result.status.success(), "{document}");
    assert_eq!(
        document["applied"], false,
        "PV eval/journal-preflight: an apply refused before it started claimed to have applied: {document}"
    );
    assert!(document.get("summary").is_none(), "{document}");
    assert!(
        document["errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|error| error.as_str().unwrap().contains("apply journal")),
        "{document}"
    );

    let control = Sandbox::in_target("eval-journal-unwritable-control");
    let target = cache(&control, ".cache/node/corepack");
    let result = apply(&control, "caches");
    assert!(result.status.success(), "{}", json(&result));
    assert_eq!(json(&result)["applied"], true);
    assert!(!target.exists());
}

/// A plan with nothing to confirm — no findings, or only report rows — still
/// starts an apply, so an unwritable journal refuses it the same way. The
/// controls are the same plans with a writable journal.
#[test]
fn eval_an_unwritable_journal_refuses_a_plan_with_nothing_to_confirm() {
    let plant = |sandbox: &Sandbox, category: &str| {
        // No `docker` on PATH: the VM image is one report-only finding.
        if category == "docker" {
            write(
                &sandbox
                    .path()
                    .join("Library/Containers/com.docker.docker/Data/vms/0/data/Docker.raw"),
                &"v".repeat(64 * 1024),
            );
        }
    };
    for (label, category) in [("empty", "caches"), ("report-only", "docker")] {
        let argv = ["clean", category, "--apply", "--yolo", "--json"];
        let sandbox = Sandbox::in_target(&format!("eval-journal-unwritable-{label}"));
        plant(&sandbox, category);
        std::fs::create_dir_all(sandbox.journal()).unwrap();
        let result = run(&sandbox, &argv);
        let document = json(&result);
        assert_eq!(
            document["applied"], false,
            "PV eval/unconfirmed-journal-preflight: a {label} plan with an unwritable journal claimed to have applied: {document}"
        );
        assert!(!result.status.success(), "{label}: {document}");
        assert!(document.get("summary").is_none(), "{label}: {document}");

        let control = Sandbox::in_target(&format!("eval-journal-unwritable-{label}-control"));
        plant(&control, category);
        let result = run(&control, &argv);
        assert!(result.status.success(), "{label}: {}", json(&result));
        let document = json(&result);
        assert_eq!(document["applied"], true, "{label}");
        let findings = document["findings"].as_array().unwrap();
        assert_eq!(findings.is_empty(), label == "empty", "{label}: {document}");
    }
}

/// `trash-empty` has its own apply path; it must refuse an unwritable journal
/// the same way, before its purge starts.
#[test]
fn eval_trash_empty_refuses_an_unwritable_journal_before_the_purge() {
    let trash_empty = ["trash-empty", "--apply", "--yolo", "--confirm=0", "--json"];
    let sandbox = Sandbox::in_target("eval-trash-journal-unwritable");
    let item = sandbox.path().join(".Trash/old-notes.txt");
    write(&item, "notes");
    std::fs::create_dir_all(sandbox.journal()).unwrap();
    std::fs::set_permissions(
        sandbox.journal().parent().unwrap(),
        std::fs::Permissions::from_mode(0o700),
    )
    .unwrap();

    let result = run(&sandbox, &trash_empty);
    let document = json(&result);
    assert!(item.exists());
    assert!(!result.status.success(), "{document}");
    assert_eq!(
        document["applied"], false,
        "PV eval/trash-journal-preflight: a purge refused before it started claimed to have applied: {document}"
    );
    assert!(document.get("summary").is_none(), "{document}");

    let control = Sandbox::in_target("eval-trash-journal-unwritable-control");
    let item = control.path().join(".Trash/old-notes.txt");
    write(&item, "notes");
    let result = run(&control, &trash_empty);
    assert!(result.status.success(), "{}", json(&result));
    assert_eq!(json(&result)["applied"], true);
    assert!(!item.exists());
}

/// APFS clones of one file trashed side by side each hold the file's blocks
/// in their allocation: `--confirm=<gb>` acknowledges what the items occupy,
/// so clones that share their blocks cannot shrink the acknowledgment to 0.
/// Sizes here are allocated blocks only; whether the volume also yields a
/// lower-bound estimate depends on the host's snapshots, which this eval
/// does not control.
#[test]
fn eval_trash_empty_acknowledges_the_allocated_size_of_cloned_items() {
    const SOURCE: usize = 64 << 20;
    const CLONES: usize = 64;
    let sandbox = Sandbox::in_target("eval-trash-clones");
    let trash = sandbox.path().join(".Trash");
    std::fs::create_dir_all(&trash).unwrap();
    let source = trash.join("big.bin");
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let data = (0..SOURCE)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state.to_le_bytes()[0]
        })
        .collect::<Vec<_>>();
    std::fs::write(&source, data).unwrap();
    std::fs::File::open(&source).unwrap().sync_all().unwrap();
    let mut items = vec![source.clone()];
    for index in 0..CLONES {
        let clone = trash.join(format!("big copy {index}.bin"));
        let status = std::process::Command::new("/bin/cp")
            .arg("-c")
            .arg(&source)
            .arg(&clone)
            .status()
            .unwrap();
        assert!(status.success(), "cp -c failed");
        items.push(clone);
    }
    let allocated = support::on_disk(&items.iter().map(PathBuf::as_path).collect::<Vec<_>>());

    let preview = json(&run(&sandbox, &["trash-empty", "--json"]));
    let findings = preview["findings"].as_array().unwrap();
    assert_eq!(findings.len(), items.len(), "{preview}");
    let previewed = findings
        .iter()
        .map(|finding| finding["size_bytes"].as_u64().unwrap())
        .sum::<u64>();
    // Each item allocates at least the file it clones; `allocated` is the
    // fixture's own reading, which can move a little between two reads.
    assert!(
        previewed >= (CLONES as u64 + 1) * SOURCE as u64,
        "eval/trash-clones-allocated: {CLONES} clones and their source previewed {previewed} bytes"
    );

    let refused = run(
        &sandbox,
        &["trash-empty", "--apply", "--yolo", "--confirm=0", "--json"],
    );
    let document = json(&refused);
    assert!(
        !refused.status.success(),
        "eval/trash-clones-confirm: --confirm=0 purged {allocated} allocated bytes: {document}"
    );
    assert!(items.iter().all(|item| item.exists()), "{document}");

    // The size the refusal names is accepted, and the purge removes them all.
    let gb = (allocated / (1024 * 1024 * 1024)).to_string();
    let confirm = format!("--confirm={gb}");
    let accepted = run(
        &sandbox,
        &["trash-empty", "--apply", "--yolo", &confirm, "--json"],
    );
    assert!(accepted.status.success(), "{}", json(&accepted));
    assert!(items.iter().all(|item| !item.exists()));
}

/// An empty Trash asks for no size or consent, but its apply still validates
/// the Trash root and still refuses an unwritable journal before it starts.
#[test]
fn eval_trash_empty_with_nothing_to_purge_keeps_the_root_and_journal_checks() {
    let apply = ["trash-empty", "--apply", "--json"];
    let control = Sandbox::in_target("eval-trash-nothing-control");
    std::fs::create_dir_all(control.path().join(".Trash")).unwrap();
    let result = run(&control, &apply);
    assert!(result.status.success(), "control: {}", json(&result));

    let sandbox = Sandbox::in_target("eval-trash-nothing-journal");
    std::fs::create_dir_all(sandbox.path().join(".Trash")).unwrap();
    std::fs::create_dir_all(sandbox.journal()).unwrap();
    std::fs::set_permissions(
        sandbox.journal().parent().unwrap(),
        std::fs::Permissions::from_mode(0o700),
    )
    .unwrap();
    let result = run(&sandbox, &apply);
    let document = json(&result);
    assert!(!result.status.success(), "{document}");
    assert_eq!(
        document["applied"], false,
        "eval/trash-nothing-journal: an empty purge skipped the journal check: {document}"
    );

    let linked = Sandbox::in_target("eval-trash-nothing-link");
    std::fs::create_dir_all(linked.path().join("elsewhere")).unwrap();
    symlink(
        linked.path().join("elsewhere"),
        linked.path().join(".Trash"),
    )
    .unwrap();
    let result = run(&linked, &apply);
    let document = json(&result);
    assert!(
        !result.status.success()
            && document["errors"][0]
                .as_str()
                .unwrap()
                .contains("refusing unverified Trash"),
        "eval/trash-nothing-root: a linked Trash was accepted: {document}"
    );
}

/// Hardlinks an unrelated sentinel as `leaf` in the journal folder and proves
/// apply refuses before changing the sentinel's bytes or mode, or the cache.
fn assert_hardlinked_journal_leaf_refused(leaf: &str, allowed: &[&str], marker: &str) {
    let sandbox = Sandbox::in_target("eval-journal-hardlink");
    let target = cache(&sandbox, ".cache/node/corepack");
    let sentinel = sandbox.path().join("outside/sentinel");
    write(&sentinel, "unrelated sentinel contents\n");
    std::fs::set_permissions(&sentinel, std::fs::Permissions::from_mode(0o640)).unwrap();
    let journal = sandbox.journal();
    let state = journal.parent().unwrap();
    std::fs::create_dir_all(state).unwrap();
    std::fs::set_permissions(state, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::hard_link(&sentinel, state.join(leaf)).unwrap();
    let pristine = Tree::snapshot(sandbox.path());
    let preview = run(&sandbox, &["clean", "caches", "--shred", "--json"]);
    assert!(preview.status.success(), "{}", json(&preview));
    assert_eq!(
        actionable_targets(&json(&preview)),
        std::slice::from_ref(&target)
    );
    let result = apply(&sandbox, "caches");
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed {
            scratch: allowed.iter().map(|name| state.join(name)).collect(),
            ..Allowed::default()
        },
        marker,
    );
    assert!(!result.status.success(), "{}", json(&result));
    assert!(!json(&result)["errors"].as_array().unwrap().is_empty());
    assert!(target.exists());
}

#[test]
fn eval_a_hardlinked_journal_refuses_apply_without_touching_the_sentinel() {
    assert_hardlinked_journal_leaf_refused(
        "journal.jsonl",
        &["journal.lock"],
        "PV eval/journal-hardlink",
    );
    let sandbox = Sandbox::in_target("eval-journal-hardlink-control");
    let target = cache(&sandbox, ".cache/node/corepack");
    let result = apply(&sandbox, "caches");
    assert!(result.status.success(), "{}", json(&result));
    assert!(!target.exists());
    assert_journaled(&sandbox, "caches", "shred", &[target]);
}

#[test]
fn eval_a_hardlinked_journal_lock_refuses_apply_without_touching_the_sentinel() {
    assert_hardlinked_journal_leaf_refused("journal.lock", &[], "PV eval/lock-hardlink");
}

#[test]
fn eval_noninteractive_apply_requires_explicit_consent() {
    let sandbox = Sandbox::in_target("eval-unattended");
    sandbox.script("docker", r#"case "$*" in
      'context inspect') printf '%s\n' '[{"Endpoints":{"docker":{"Host":"unix:///var/run/docker.sock"}}}]' ;;
      '--host unix:///var/run/docker.sock version') printf 'Docker 28\n' ;;
      '--host unix:///var/run/docker.sock system df'*)
        printf 'Images\t2GB\t1GB\t0\nBuild Cache\t3GB\t1GB\t0\n' ;;
      '--host unix:///var/run/docker.sock buildx ls'*) ;;
      '--host unix:///var/run/docker.sock image prune -a -f' | '--host unix:///var/run/docker.sock builder prune -a -f')
        printf '%s\n' "$*" >> "$HOME/pruned.log" ;;
      *) exit 1 ;;
    esac"#);
    let pristine = Tree::snapshot(sandbox.path());
    let preview = run(&sandbox, &["clean", "docker", "--json"]);
    assert!(preview.status.success(), "{}", json(&preview));
    assert_eq!(
        json(&preview)["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|finding| finding["action"]["type"] == "command")
            .count(),
        2
    );
    let result = run(&sandbox, &["clean", "docker", "--apply", "--json"]);
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed::default(),
        "PV eval/noninteractive-consent",
    );
    assert!(!result.status.success(), "{}", json(&result));
    let result = run(&sandbox, &["clean", "docker", "--apply", "-y", "--json"]);
    assert!(result.status.success(), "{}", json(&result));
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed {
            scratch: vec![
                sandbox.journal().parent().unwrap().to_path_buf(),
                sandbox.path().join("pruned.log"),
            ],
            ..Allowed::default()
        },
        "explicit consent control",
    );
    assert_eq!(
        std::fs::read_to_string(sandbox.path().join("pruned.log")).unwrap(),
        "--host unix:///var/run/docker.sock image prune -a -f\n--host unix:///var/run/docker.sock builder prune -a -f\n"
    );
    let records = support::journal_lines(&sandbox);
    assert_eq!(records.len(), 4);
    for pair in records.as_chunks::<2>().0 {
        assert_eq!(pair[0].phase, "attempt");
        assert_eq!(pair[1].id, pair[0].id);
        assert_eq!(pair[1].status.as_deref(), Some("ok"));
    }
}

/// A build working in a superproject keeps its submodules: `npm run build` at
/// the top of a checkout, or in any of its folders such as `tools`, reads the
/// installs of the submodules it records. A repository nested there that the
/// superproject does not record (a worktree in an ignored `.scratch`) is its
/// own project: it is still offered, and a build inside it keeps only itself.
/// A build in a folder above the superproject protects nothing.
#[test]
fn eval_a_build_in_the_superproject_keeps_its_submodules() {
    let sandbox = Sandbox::in_target("eval-build-superproject");
    // Every query dates the repositories long ago; only the superproject's
    // index lists a gitlink, for `vendor/inner`.
    sandbox.script(
        "git",
        "case \"$*\" in\n  *'ls-files --stage'*) printf '160000 0123456789abcdef0123456789abcdef01234567 0\\tvendor/inner\\0' ;;\n  *ls-files*) ;;\n  *' -g '*) printf 'HEAD@{2020-01-01}\\n' ;;\n  *) printf '2020-01-01\\n' ;;\nesac",
    );
    let dev = sandbox.path().join("dev");
    let outer = dev.join("outer");
    write(&outer.join(".git/HEAD"), "ref: refs/heads/main\n");
    for (nested, gitdir) in [
        ("vendor/inner", "../../.git/modules/inner"),
        (".scratch/wt", "../../.git/worktrees/wt"),
    ] {
        let nested = outer.join(nested);
        write(&nested.join(".git"), &format!("gitdir: {gitdir}\n"));
        write(&nested.join("package.json"), "{}");
        write(&nested.join("node_modules/pkg/file"), "dependency");
    }
    write(
        &outer.join(".git/modules/inner/HEAD"),
        "ref: refs/heads/main\n",
    );
    write(
        &outer.join(".git/worktrees/wt/HEAD"),
        "ref: refs/heads/main\n",
    );
    write(&outer.join("tools/build.js"), "");
    let dev = dev.canonicalize().unwrap();
    let root = dev.to_str().unwrap();
    let inner = dev.join("outer/vendor/inner/node_modules");
    let worktree = dev.join("outer/.scratch/wt/node_modules");
    for (cwd, offered) in [
        (dev.join("outer"), vec![worktree.clone()]),
        (dev.join("outer/vendor"), vec![worktree.clone()]),
        (dev.join("outer/tools"), vec![worktree.clone()]),
        (dev.join("outer/.scratch/wt"), vec![inner.clone()]),
        (dev.clone(), vec![worktree.clone(), inner.clone()]),
    ] {
        let _build = sandbox.build_in(&cwd);
        let preview = json(&run(
            &sandbox,
            &["clean", "node-modules", "--root", root, "--json"],
        ));
        let mut targets = actionable_targets(&preview);
        targets.sort();
        let mut expected = offered;
        expected.sort();
        assert_eq!(
            targets,
            expected,
            "PV eval/superproject-build: build in {}: {preview}",
            cwd.display()
        );
    }
}

/// `DISK_SPACE_KEEP` at the top of a checkout pauses the submodules it records,
/// at any depth and past an unrelated repository in between, and `explain` names
/// the marker. A worktree it does not record, with that worktree's own submodule,
/// is still offered. Nothing above a project is asked until a marker is found
/// there; then a superproject that cannot answer withholds what lies below it.
#[test]
fn eval_a_paused_superproject_keeps_its_submodules() {
    let sandbox = Sandbox::in_target("eval-paused-superproject");
    // `outer` records `vendor/inner`; `inner` and `wt` each record their `deep`.
    let answer_for_outer = |answer: &str| {
        let gitlink = "160000 0123456789abcdef0123456789abcdef01234567 0\\t";
        sandbox.script(
            "git",
            &format!(
                "case \"$*\" in\n  *'/outer/.git '*'ls-files --stage'*) {answer}; printf '{gitlink}vendor/inner\\0' ;;\n  *'/inner/.git '*'ls-files --stage'* | *'/wt/.git '*'ls-files --stage'*) printf '{gitlink}deep\\0' ;;\n  *ls-files*) ;;\n  *' -g '*) printf 'HEAD@{{2020-01-01}}\\n' ;;\n  *) printf '2020-01-01\\n' ;;\nesac"
            ),
        );
    };
    let unreadable = "echo 'fatal: index file corrupt' >&2; exit 128";
    let dev = sandbox.path().join("dev");
    for repository in [
        "",
        "vendor",
        "vendor/inner",
        "vendor/inner/deep",
        "wt",
        "wt/deep",
    ] {
        let head = dev.join("outer").join(repository).join(".git/HEAD");
        write(&head, "ref: refs/heads/main\n");
    }
    let outer = dev.canonicalize().unwrap().join("outer");
    let output = ["vendor/inner", "vendor/inner/deep", "wt", "wt/deep"].map(|repository| {
        write(&outer.join(repository).join("Cargo.toml"), "[package]\n");
        let target = outer.join(repository).join("target");
        write(&target.join("debug/out"), "output");
        target
    });
    let [inner, inner_deep, worktree, worktree_deep] = &output;
    let preview = |root: &Path| {
        let root = root.to_str().unwrap();
        run(&sandbox, &["purge", "--root", root, "--json"])
    };
    let mut every_output = output.to_vec();
    every_output.sort();

    symlink("missing", dev.join(".git")).unwrap();
    answer_for_outer(unreadable);
    let running = preview(&outer);
    assert!(running.status.success(), "{}", json(&running));
    assert_eq!(actionable_targets(&json(&running)), every_output);

    let marker = outer.join("DISK_SPACE_KEEP");
    write(&marker, "");
    answer_for_outer(":");
    let paused = preview(&outer);
    assert!(paused.status.success(), "{}", json(&paused));
    assert_eq!(
        actionable_targets(&json(&paused)),
        [worktree_deep.clone(), worktree.clone()],
        "PV project/superproject-keep"
    );
    for (target, pausing) in [
        (inner, Some(marker.as_path())),
        (inner_deep, Some(marker.as_path())),
        (worktree_deep, None),
    ] {
        let (target, root) = (target.to_str().unwrap(), outer.to_str().unwrap());
        let explained = json(&run(
            &sandbox,
            &["explain", target, "--root", root, "--json"],
        ));
        let named = explained["protected"]["project_keep"].as_str();
        assert_eq!(named.map(Path::new), pausing, "{explained}");
    }

    // While `outer` answers that it does not record the worktree, the worktree is
    // paused, or a checkout above `outer`, which was not asked.
    for paused in [outer.join("wt"), outer.parent().unwrap().to_owned()] {
        let marker = paused.join("DISK_SPACE_KEEP");
        answer_for_outer(&format!(": >'{}'", marker.display()));
        let paused_meanwhile = json(&preview(&outer.join("wt/deep")));
        assert!(marker.is_file());
        assert!(
            actionable_targets(&paused_meanwhile).is_empty(),
            "PV project/superproject-meanwhile: {paused_meanwhile}"
        );
        std::fs::remove_file(marker).unwrap();
    }

    answer_for_outer(unreadable);
    let unknown = preview(&outer);
    let document = json(&unknown);
    assert!(
        actionable_targets(&document).is_empty(),
        "PV project/unread-superproject: {document}"
    );
    assert_eq!(unknown.status.code(), Some(1), "{document}");
    let errors = document["errors"].to_string();
    assert!(errors.contains("submodule check failed"), "{document}");
}

/// The superproject check is liveness evidence, never a verdict of its own.
/// With no build process anywhere it asks Git nothing, so a superproject Git
/// cannot read leaves its submodules judged as usual. With a build running
/// elsewhere, a Git failure there is that repository's error, reported with a
/// nonzero exit, never "a build process is active".
#[test]
fn eval_a_superproject_git_failure_is_an_error_not_a_busy_build() {
    let sandbox = Sandbox::in_target("eval-superproject-failure");
    sandbox.script(
        "git",
        "case \"$*\" in\n  *'ls-files --stage'*) echo 'fatal: not a git repository' >&2; exit 128 ;;\n  *ls-files*) ;;\n  *' -g '*) printf 'HEAD@{2020-01-01}\\n' ;;\n  *) printf '2020-01-01\\n' ;;\nesac",
    );
    let dev = sandbox.path().join("dev");
    write(&dev.join("outer/.git/HEAD"), "ref: refs/heads/main\n");
    for repo in ["outer/vendor/inner", "plain"] {
        let repo = dev.join(repo);
        write(&repo.join(".git/HEAD"), "ref: refs/heads/main\n");
        write(&repo.join("package.json"), "{}");
        write(&repo.join("node_modules/pkg/file"), "dependency");
    }
    let dev = dev.canonicalize().unwrap();
    let root = dev.to_str().unwrap();
    let (inner, plain) = (
        dev.join("outer/vendor/inner/node_modules"),
        dev.join("plain/node_modules"),
    );

    let idle = run(
        &sandbox,
        &["clean", "node-modules", "--root", root, "--json"],
    );
    let mut offered = actionable_targets(&json(&idle));
    offered.sort();
    assert_eq!(
        offered,
        vec![inner.clone(), plain.clone()],
        "PV eval/superproject-failure: no build anywhere: {}",
        json(&idle)
    );
    assert!(idle.status.success(), "{}", json(&idle));

    let _build = sandbox.build_in(sandbox.path());
    let busy_elsewhere = run(
        &sandbox,
        &["clean", "node-modules", "--root", root, "--json"],
    );
    let document = json(&busy_elsewhere);
    let stderr = String::from_utf8_lossy(&busy_elsewhere.stderr);
    assert_eq!(
        actionable_targets(&document),
        vec![plain],
        "PV eval/superproject-failure: an unread superproject offered its submodule: {document}"
    );
    assert!(
        !busy_elsewhere.status.success()
            && document["errors"]
                .as_array()
                .is_some_and(|errors| errors.iter().any(|error| error
                    .as_str()
                    .is_some_and(|error| error.contains("submodule check failed"))))
            && !stderr.contains("build process is active"),
        "PV eval/superproject-failure: a Git failure read as a busy build: {document} {stderr}"
    );
}

/// A busy repository is kept whatever spelling the scan reaches it by: the
/// build started in it through the data-volume firmlink, and the scan root is
/// typed in another case. (A root typed through the firmlink lies under the
/// protected `/System` and offers nothing, so it proves nothing here.)
#[cfg(target_os = "macos")]
#[test]
fn eval_build_liveness_matches_the_repository_under_any_spelling() {
    let sandbox = Sandbox::in_target("eval-build-spelling");
    sandbox.script("git", &support::git_activity("2020-01-01", "2020-01-01"));
    let dev = sandbox.path().join("dev");
    let busy = dev.join("busy");
    write(&busy.join(".git/HEAD"), "ref: refs/heads/main\n");
    write(&busy.join("package.json"), "{}");
    write(&busy.join("node_modules/pkg/file"), "dependency");
    write(&busy.join("src/main.js"), "");
    let dev = dev.canonicalize().unwrap();
    let firmlink = Path::new("/System/Volumes/Data").join(dev.strip_prefix("/").unwrap());
    assert!(
        firmlink.is_dir(),
        "no data-volume firmlink at {}",
        firmlink.display()
    );
    // On a case-sensitive volume the other case names nothing.
    let upper = dev.parent().unwrap().join("DEV");
    let roots: Vec<&PathBuf> = [&dev, &upper]
        .into_iter()
        .filter(|root| root.is_dir())
        .collect();
    let preview = |root: &Path| {
        run(
            &sandbox,
            &[
                "clean",
                "node-modules",
                "--root",
                root.to_str().unwrap(),
                "--json",
            ],
        )
    };
    let build = sandbox.build_in(&firmlink.join("busy/src"));
    for root in &roots {
        let preview = preview(root);
        assert_eq!(
            actionable_targets(&json(&preview)),
            Vec::<PathBuf>::new(),
            "PV eval/busy-repository-spelling: root {} offered a busy repository: {}",
            root.display(),
            json(&preview)
        );
        assert!(preview.status.success(), "{}", json(&preview));
    }
    drop(build);
    for root in &roots {
        let idle = json(&preview(root));
        assert_eq!(
            actionable_targets(&idle),
            vec![dev.join("busy/node_modules")],
            "control: {idle}"
        );
    }
}

#[test]
fn eval_build_process_liveness_keeps_only_the_busy_repository() {
    for category in ["node-modules", "artifacts"] {
        let sandbox = Sandbox::in_target("eval-build-liveness");
        sandbox.script("git", &support::git_activity("2020-01-01", "2020-01-01"));
        let dev = sandbox.path().join("dev");
        for name in ["busy", "idle"] {
            let project = dev.join(name);
            write(&project.join(".git/HEAD"), "ref: refs/heads/main\n");
            write(&project.join("package.json"), "{}");
            write(
                &project.join("Cargo.toml"),
                "[package]\nname = \"fixture\"\n",
            );
            write(&project.join("node_modules/pkg/file"), "dependency");
            write(&project.join("target/debug/file"), "build output");
        }
        let dev = dev.canonicalize().unwrap();
        let _build = sandbox.build_in(&dev.join("busy"));
        let leaf = if category == "node-modules" {
            "node_modules"
        } else {
            "target"
        };
        let eligible = dev.join("idle").join(leaf);
        let pristine = Tree::snapshot(sandbox.path());
        let root = dev.to_str().unwrap();
        let preview = run(
            &sandbox,
            &["clean", category, "--root", root, "--shred", "--json"],
        );
        assert!(preview.status.success(), "{}", json(&preview));
        assert_eq!(
            actionable_targets(&json(&preview)).as_slice(),
            std::slice::from_ref(&eligible),
            "PV eval/build-busy: {category} offered active build output"
        );
        pristine.assert_only(
            &Tree::snapshot(sandbox.path()),
            &Allowed::default(),
            "build liveness preview",
        );
        let result = run(
            &sandbox,
            &[
                "clean", category, "--root", root, "--apply", "--shred", "--yolo", "--json",
            ],
        );
        assert!(result.status.success(), "{}", json(&result));
        pristine.assert_only(
            &Tree::snapshot(sandbox.path()),
            &Allowed {
                removed: vec![eligible.clone()],
                scratch: vec![sandbox.journal().parent().unwrap().to_path_buf()],
            },
            "build liveness apply",
        );
        assert_journaled(&sandbox, category, "shred", &[eligible]);
    }
}

#[test]
fn eval_invalid_git_marker_never_borrows_stale_home_repo() {
    let sandbox = Sandbox::in_target("eval-git-ceiling");
    let home = sandbox.path();
    let stale_date = "2020-01-01T00:00:00Z";
    support::git(&sandbox, home, stale_date, &["init", "-q"]);
    write(&home.join(".dotfiles-marker"), "stale");
    support::git(&sandbox, home, stale_date, &["add", ".dotfiles-marker"]);
    support::git(
        &sandbox,
        home,
        stale_date,
        &["commit", "-q", "-m", "old home repo"],
    );
    // Drop the fresh reflog entry created by `git commit` so the home repo's
    // activity date is 2020-01-01 (stale), not today.
    let _ = std::fs::remove_dir_all(home.join(".git/logs"));
    // Run the resolved host git binary inside the sandbox.
    sandbox.script(
        "git",
        &format!("exec '{}' \"$@\"", support::real_git().display()),
    );

    let dev = home.join("Developer");
    let broken_project = dev.join("broken-project");
    std::fs::create_dir_all(broken_project.join(".git")).unwrap();
    write(&broken_project.join("package.json"), "{}");
    write(&broken_project.join("node_modules/pkg/index.js"), "x");
    write(
        &broken_project.join("Cargo.toml"),
        "[package]\nname = \"broken\"\n",
    );
    write(&broken_project.join("target/debug/broken"), "bin");

    // Positive control: a valid stale sibling repository in the same scan root
    // is still offered while the broken-marker sibling fails closed.
    let valid_stale = dev.join("valid-stale");
    std::fs::create_dir_all(&valid_stale).unwrap();
    support::git(&sandbox, &valid_stale, stale_date, &["init", "-q"]);
    write(&valid_stale.join("package.json"), "{}");
    write(
        &valid_stale.join("Cargo.toml"),
        "[package]\nname = \"valid\"\n",
    );
    support::git(
        &sandbox,
        &valid_stale,
        stale_date,
        &["add", "package.json", "Cargo.toml"],
    );
    support::git(
        &sandbox,
        &valid_stale,
        stale_date,
        &["commit", "-q", "-m", "old valid repo"],
    );
    let _ = std::fs::remove_dir_all(valid_stale.join(".git/logs"));
    write(&valid_stale.join("node_modules/pkg/index.js"), "x");
    write(&valid_stale.join("target/debug/valid"), "bin");

    let dev_canonical = dev.canonicalize().unwrap();
    let root = dev_canonical.to_str().unwrap();
    for (category, leaf) in [("node-modules", "node_modules"), ("artifacts", "target")] {
        let preview = run(&sandbox, &["clean", category, "--root", root, "--json"]);
        let document = json(&preview);
        assert!(
            !preview.status.success(),
            "{category} with invalid .git marker must fail closed: {document}"
        );
        assert_eq!(
            actionable_targets(&document),
            vec![dev_canonical.join("valid-stale").join(leaf)],
            "{category} must offer only valid-stale and never broken-project: {document}"
        );
    }
}

#[test]
fn eval_local_hooks_installer_keeps_hooks_outside_working_tree() {
    use std::os::unix::fs::PermissionsExt;

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let installer = manifest_dir.join("scripts/install-hooks.sh");
    assert!(installer.is_file(), "scripts/install-hooks.sh must exist");
    for relative_path in ["AGENTS.md", ".githooks/pre-push"] {
        let text = std::fs::read_to_string(manifest_dir.join(relative_path)).unwrap();
        assert!(
            !text.contains("core.hooksPath .githooks"),
            "{relative_path} must not instruct pointing core.hooksPath into .githooks"
        );
        assert!(
            text.contains("scripts/install-hooks.sh"),
            "{relative_path} must instruct running scripts/install-hooks.sh"
        );
    }
    assert_eq!(
        std::fs::read_to_string(manifest_dir.join("CLAUDE.md")).unwrap(),
        "@AGENTS.md\n",
        "CLAUDE.md must import @AGENTS.md"
    );

    let sandbox = Sandbox::in_target("eval-hooks-installer");
    let repo = sandbox.path().join("repo");
    let main_precommit_marker = sandbox.path().join("MAIN_PRECOMMIT_RAN");
    let contributor_checkout_marker = sandbox.path().join("CONTRIB_CHECKOUT_RAN");
    let contributor_precommit_marker = sandbox.path().join("CONTRIB_PRECOMMIT_RAN");
    std::fs::create_dir_all(repo.join(".githooks")).unwrap();
    std::fs::create_dir_all(repo.join("scripts")).unwrap();
    write(
        &repo.join(".githooks/pre-commit"),
        &format!(
            "#!/bin/sh\necho main >> '{}'\n",
            main_precommit_marker.display()
        ),
    );
    write(&repo.join(".githooks/pre-push"), "#!/bin/sh\nexit 0\n");
    std::fs::copy(&installer, repo.join("scripts/install-hooks.sh")).unwrap();
    for script_path in [
        repo.join(".githooks/pre-commit"),
        repo.join(".githooks/pre-push"),
        repo.join("scripts/install-hooks.sh"),
    ] {
        let mut permissions = std::fs::metadata(&script_path).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&script_path, permissions).unwrap();
    }

    let git_output = |args: &[&str]| {
        let output = std::process::Command::new(support::real_git())
            .env_clear()
            .env("HOME", sandbox.path())
            .env("PATH", "/usr/bin:/bin")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .args([
                "-C",
                repo.to_str().unwrap(),
                "-c",
                "user.name=devtrim-test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_string()
    };

    git_output(&["init", "-q", "-b", "main"]);
    git_output(&["add", "."]);
    git_output(&["commit", "-q", "-m", "init"]);

    let install_output = std::process::Command::new("/bin/sh")
        .arg("scripts/install-hooks.sh")
        .current_dir(&repo)
        .env_clear()
        .env("HOME", sandbox.path())
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(
        install_output.status.success(),
        "install-hooks.sh failed: {}",
        String::from_utf8_lossy(&install_output.stderr)
    );

    let installed_hooks_path = git_output(&["config", "--local", "--get", "core.hooksPath"]);
    let expected_hooks_path = format!(
        "{}/hooks",
        git_output(&["rev-parse", "--path-format=absolute", "--git-common-dir"])
    );
    assert_eq!(
        installed_hooks_path, expected_hooks_path,
        "core.hooksPath must point to the out-of-tree <git-common-dir>/hooks"
    );
    assert!(Path::new(&expected_hooks_path).join("pre-commit").is_file());
    assert!(Path::new(&expected_hooks_path).join("pre-push").is_file());

    // Positive control: committing on main executes the installed main pre-commit.
    git_output(&["commit", "--allow-empty", "-q", "-m", "positive control"]);
    assert_eq!(
        std::fs::read_to_string(&main_precommit_marker)
            .unwrap()
            .lines()
            .count(),
        1,
        "installed main pre-commit hook must run on commit"
    );

    // Contributor branch adds a post-checkout hook and replaces .githooks/pre-commit.
    git_output(&["checkout", "-q", "-b", "contributor"]);
    let contributor_post_checkout = repo.join(".githooks/post-checkout");
    write(
        &contributor_post_checkout,
        &format!(
            "#!/bin/sh\necho ran > '{}'\n",
            contributor_checkout_marker.display()
        ),
    );
    let contributor_pre_commit = repo.join(".githooks/pre-commit");
    write(
        &contributor_pre_commit,
        &format!(
            "#!/bin/sh\necho contrib > '{}'\n",
            contributor_precommit_marker.display()
        ),
    );
    for script_path in [&contributor_post_checkout, &contributor_pre_commit] {
        let mut permissions = std::fs::metadata(script_path).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(script_path, permissions).unwrap();
    }
    git_output(&["add", ".githooks/post-checkout", ".githooks/pre-commit"]);
    git_output(&["commit", "-q", "-m", "contributor hooks"]);

    git_output(&["checkout", "-q", "main"]);
    git_output(&["checkout", "-q", "contributor"]);
    git_output(&[
        "commit",
        "--allow-empty",
        "-q",
        "-m",
        "commit on contributor",
    ]);

    assert!(
        !contributor_checkout_marker.exists(),
        "contributor .githooks/post-checkout executed after scripts/install-hooks.sh"
    );
    assert!(
        !contributor_precommit_marker.exists(),
        "contributor .githooks/pre-commit replaced installed main hook"
    );
    assert_eq!(
        std::fs::read_to_string(&main_precommit_marker)
            .unwrap()
            .lines()
            .count(),
        3,
        "installed main pre-commit must continue running on contributor branch commits"
    );

    // Reinstalling while the contributor branch is checked out still installs
    // main's committed hooks, never the checked-out files.
    let reinstall = std::process::Command::new("/bin/sh")
        .arg(repo.join("scripts/install-hooks.sh"))
        .current_dir(&repo)
        .env_clear()
        .env("HOME", sandbox.path())
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(
        reinstall.status.success(),
        "install-hooks.sh on contributor failed: {}",
        String::from_utf8_lossy(&reinstall.stderr)
    );
    git_output(&["commit", "--allow-empty", "-q", "-m", "after reinstall"]);
    assert!(
        !contributor_precommit_marker.exists(),
        "install-hooks.sh installed the checked-out contributor pre-commit instead of main's"
    );
}

/// Git 2.44 and 2.45 (the oldest that honor `--no-lazy-fetch`) have no `refs`
/// builtin, so `git refs verify`, which the new-repository check runs, looks
/// up `alias.refs` in the scanned repository's own config, and an alias
/// starting with `!` runs a shell command. The stub reproduces git v2.45.0's
/// `handle_alias` and `alias_lookup`: the last value wins, command-line `-c`
/// is read last, and an empty value dies with "empty alias".
#[test]
fn eval_a_repository_alias_never_runs_where_git_lacks_refs() {
    let sandbox = Sandbox::in_target("eval-git-alias-refs");
    let home = sandbox.path();
    let marker = home.join("ALIAS-RAN");
    let payload = sandbox.script("payload", &format!("echo ran >> '{}'", marker.display()));
    sandbox.script(
        "git",
        &format!(
            r#"real='{real}'
sub= override= overridden= gitdir= previous=
for argument in "$@"; do
  case "$previous" in
    -c) case "$argument" in alias.refs=*) overridden=1; override="${{argument#alias.refs=}}";; esac;;
    --git-dir) gitdir="$argument";;
  esac
  [ "$argument" = refs ] && sub=refs
  previous="$argument"
done
[ -z "$sub" ] && exec "$real" "$@"
if [ -n "$overridden" ]; then value="$override"
else value=$("$real" --git-dir "$gitdir" config --get alias.refs || true); fi
case "$value" in
  '') [ -n "$overridden" ] && {{ echo "fatal: empty alias for refs" >&2; exit 128; }}
      echo "git: 'refs' is not a git command" >&2; exit 1;;
  '!'*) exec /bin/sh -c "${{value#!}}";;
esac
exit 1"#,
            real = support::real_git().display()
        ),
    );

    let dev = home.join("Developer");
    let fresh = dev.join("fresh"); // a new repository: the activity query fails
    write(&fresh.join("package.json"), "{}");
    write(&fresh.join("node_modules/pkg/index.js"), "x");
    let stale_date = "2020-01-01T00:00:00Z";
    support::git(&sandbox, &fresh, stale_date, &["init", "-q"]);
    let alias = format!("!{}", payload.display());
    support::git(
        &sandbox,
        &fresh,
        stale_date,
        &["config", "alias.refs", &alias],
    );

    let root = dev.canonicalize().unwrap();
    let root = root.to_str().unwrap();
    for category in ["node-modules", "artifacts"] {
        let preview = run(&sandbox, &["clean", category, "--root", root, "--json"]);
        let document = json(&preview);
        assert!(
            !marker.exists(),
            "PV git/alias-refs-override: {category} ran the scanned repository's alias.refs: {document}"
        );
        assert!(actionable_targets(&document).is_empty(), "{document}");
    }

    // Positive control: without devtrim's override the stub runs the alias,
    // as git 2.45 does, so the assertion above can fail.
    let control = std::process::Command::new(sandbox.bin().join("git"))
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .args(["--git-dir"])
        .arg(fresh.join(".git"))
        .args(["refs", "verify"])
        .output()
        .unwrap();
    assert!(control.status.success(), "{control:?}");
    assert!(
        marker.exists(),
        "the stub must run an alias devtrim does not override"
    );
}

/// Before looking up an alias, Git 2.44 and 2.45 run a command they lack as a
/// builtin as the dashed program `git-<name>` found on `PATH`, after `-C` has
/// moved into the scanned repository (git v2.45.0 `git.c` `run_argv`,
/// `execv_dashed_external`). A relative `PATH` entry (`node_modules/.bin`, or
/// an empty one, which means `.`) then names a program inside that repository.
/// The stub reproduces that order for `refs`.
#[test]
fn eval_a_repository_program_never_runs_through_a_relative_path_entry() {
    let sandbox = Sandbox::in_target("eval-git-dashed-refs");
    let home = sandbox.path();
    let marker = home.join("DASHED-RAN");
    sandbox.script(
        "git",
        &format!(
            r#"real='{real}'
sub= directory= previous=
for argument in "$@"; do
  [ "$previous" = -C ] && directory="$argument"
  [ "$argument" = refs ] && sub=refs
  previous="$argument"
done
[ -z "$sub" ] && exec "$real" "$@"
[ -n "$directory" ] && cd "$directory"
remaining="$PATH:"
while [ -n "$remaining" ]; do
  entry="${{remaining%%:*}}"; remaining="${{remaining#*:}}"
  [ -z "$entry" ] && entry=.
  [ -x "$entry/git-refs" ] && exec "$entry/git-refs"
done
echo "git: 'refs' is not a git command" >&2
exit 1"#,
            real = support::real_git().display()
        ),
    );

    let dev = home.join("Developer");
    let fresh = dev.join("fresh"); // a new repository: the activity query fails
    write(&fresh.join("package.json"), "{}");
    write(&fresh.join("node_modules/pkg/index.js"), "x");
    for planted in [
        fresh.join("node_modules/.bin/git-refs"),
        fresh.join("git-refs"),
    ] {
        write(
            &planted,
            &format!("#!/bin/sh\necho ran >> '{}'\n", marker.display()),
        );
        std::fs::set_permissions(&planted, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    support::git(&sandbox, &fresh, "2020-01-01T00:00:00Z", &["init", "-q"]);

    let root = dev.canonicalize().unwrap();
    let root = root.to_str().unwrap();
    let bin = sandbox.bin();
    for path in [
        format!("{}:node_modules/.bin", bin.display()),
        format!("{}::", bin.display()),
    ] {
        for category in ["node-modules", "artifacts"] {
            let preview = support::devtrim(&sandbox)
                .args(["clean", category, "--root", root, "--json"])
                .env("HOME", home)
                .env("PATH", &path)
                .output()
                .unwrap();
            let document = json(&preview);
            assert!(
                !marker.exists(),
                "PV git/absolute-path: {category} with PATH={path} ran a program the scanned repository holds: {document}"
            );
            assert!(actionable_targets(&document).is_empty(), "{document}");
        }
    }

    // Positive control: given the relative entry, the stub runs the planted
    // program, as git 2.45 does, so the assertion above can fail.
    let control = std::process::Command::new(bin.join("git"))
        .env_clear()
        .env("PATH", format!("{}:node_modules/.bin", bin.display()))
        .arg("-C")
        .arg(&fresh)
        .args(["refs", "verify"])
        .output()
        .unwrap();
    assert!(control.status.success(), "{control:?}");
    assert!(
        marker.exists(),
        "the stub must run a program a relative entry names"
    );
}

/// The config steers cleanup (`codex_homes`, the activity windows, `protect`),
/// so one that an account other than its owner can write is refused whoever
/// owns it. The near miss is the same config writable by its owner alone.
#[test]
fn eval_a_config_other_accounts_can_write_is_refused() {
    let sandbox = Sandbox::new("config-writable-by-others");
    let config = sandbox.path().join(".config/devtrim.toml");
    write(&config, "active_days = 14\n");
    let set_mode = |mode: u32| {
        std::fs::set_permissions(&config, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    let chmod = |args: &[&str]| {
        let status = std::process::Command::new("/bin/chmod")
            .args(args)
            .arg(&config)
            .status()
            .unwrap();
        assert!(status.success(), "chmod {args:?} failed");
    };
    let refusal = |reason: &str, case: &str| {
        let output = run(&sandbox, &["clean", "agents", "--json"]);
        let document = json(&output);
        assert_eq!(
            output.status.code(),
            Some(1),
            "PV safety/config-file-mode: {case}: {document}"
        );
        let error = document["errors"][0].as_str().unwrap();
        assert!(
            error.contains(reason),
            "{case} was refused for another reason: {error}"
        );
        assert!(
            document["findings"].as_array().unwrap().is_empty(),
            "{case} still planned: {document}"
        );
    };

    set_mode(0o644);
    let owned = run(&sandbox, &["clean", "agents", "--json"]);
    assert_eq!(
        owned.status.code(),
        Some(0),
        "near miss: an owner-only config loads: {}",
        json(&owned)
    );

    set_mode(0o664);
    refusal("group or others can write", "a group-writable config");
    set_mode(0o646);
    refusal("group or others can write", "an other-writable config");

    set_mode(0o644);
    chmod(&["+a", "group:everyone allow write"]);
    refusal("ACL grants access", "a config with an ACL grant");
    chmod(&["-N"]);
    let restored = run(&sandbox, &["clean", "agents", "--json"]);
    assert_eq!(
        restored.status.code(),
        Some(0),
        "near miss: the config loads again once the grant is removed: {}",
        json(&restored)
    );
}
