//! Off-UI worker thread for `devtrim-desktop`.
//!
//! Hybrid boundary:
//! - Read-only queries call `devtrim::engine` directly in-process on a
//!   background thread so the Metal UI thread stays at 60+ fps.
//! - Every mutation spawns ONLY the verified sibling `devtrim` CLI binary paired
//!   beside `devtrim-desktop` with fixed argv, `--expect-digest <sha256>`, a
//!   900 s timeout with process-group cleanup, and a 2 MiB output cap.

use devtrim::engine::{
    ConfigSummary, DirListing, ExplainSnapshot, FindingItem, FreePlanSnapshot, GrowthReport,
    HistorySnapshot, OverviewSnapshot, StatusReport,
};
use std::io::Read as _;
use std::os::unix::process::CommandExt as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

const MUTATION_TIMEOUT: Duration = Duration::from_secs(900);
const MAX_OUTPUT_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct ApplyRequest {
    pub operation: String,
    pub size_arg: Option<String>,
    pub plan_digest: String,
    pub danger: u8,
    pub shred: bool,
    pub roots: Vec<String>,
}

/// What a read-only probe found and what it could not read. An empty list
/// means "nothing there" only when `errors` is empty too.
#[derive(Default)]
pub struct Probe {
    pub items: Vec<FindingItem>,
    pub errors: Vec<String>,
}

pub enum WorkerCmd {
    Overview {
        roots: Vec<String>,
        shred: bool,
        request: u64,
    },
    FreePlan {
        roots: Vec<String>,
        target_bytes: u64,
        size_label: String,
        shred: bool,
        selection_epoch: u64,
    },
    Explain {
        roots: Vec<String>,
        path: PathBuf,
    },
    Explorer(PathBuf),
    Growth {
        roots: Vec<String>,
        since_days: u32,
    },
    Vitals,
    History(usize),
    Config(Vec<String>),
    Apply(ApplyRequest),
}

pub enum WorkerMsg {
    Overview {
        request: u64,
        result: Result<OverviewSnapshot, String>,
    },
    FreePlan {
        size_label: String,
        shred: bool,
        selection_epoch: u64,
        result: Result<FreePlanSnapshot, String>,
    },
    Explain {
        path: PathBuf,
        result: Result<ExplainSnapshot, String>,
    },
    Explorer {
        dir: PathBuf,
        result: Result<DirListing, String>,
    },
    Growth {
        growth: Result<GrowthReport, String>,
        snapshots: Probe,
        suggest: Probe,
    },
    Vitals(StatusReport),
    History(Result<HistorySnapshot, String>),
    Config(Result<ConfigSummary, String>),
    ApplyDone {
        operation: String,
        ok: bool,
        summary: String,
        detail: String,
    },
}

pub struct WorkerBridge {
    tx: Sender<WorkerCmd>,
    rx: Receiver<WorkerMsg>,
}

impl WorkerBridge {
    pub fn spawn() -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCmd>();
        let (msg_tx, msg_rx) = mpsc::channel::<WorkerMsg>();
        std::thread::spawn(move || worker_loop(cmd_rx, msg_tx));
        Self {
            tx: cmd_tx,
            rx: msg_rx,
        }
    }

    pub fn try_recv(&self) -> Option<WorkerMsg> {
        self.rx.try_recv().ok()
    }

    pub fn request_overview(&self, roots: Vec<String>, shred: bool, request: u64) {
        let _ = self.tx.send(WorkerCmd::Overview {
            roots,
            shred,
            request,
        });
    }

    pub fn request_free_plan(
        &self,
        roots: Vec<String>,
        target_bytes: u64,
        size_label: String,
        shred: bool,
        selection_epoch: u64,
    ) {
        let _ = self.tx.send(WorkerCmd::FreePlan {
            roots,
            target_bytes,
            size_label,
            shred,
            selection_epoch,
        });
    }

    pub fn request_explain(&self, roots: Vec<String>, path: PathBuf) {
        let _ = self.tx.send(WorkerCmd::Explain { roots, path });
    }

    pub fn request_explorer(&self, dir: PathBuf) -> bool {
        self.tx.send(WorkerCmd::Explorer(dir)).is_ok()
    }

    pub fn request_growth(&self, roots: Vec<String>, since_days: u32) {
        let _ = self.tx.send(WorkerCmd::Growth { roots, since_days });
    }

    pub fn request_vitals(&self) {
        let _ = self.tx.send(WorkerCmd::Vitals);
    }

    pub fn request_history(&self, limit: usize) {
        let _ = self.tx.send(WorkerCmd::History(limit));
    }

    pub fn request_config(&self, roots: Vec<String>) {
        let _ = self.tx.send(WorkerCmd::Config(roots));
    }

    pub fn request_apply(&self, request: ApplyRequest) {
        let _ = self.tx.send(WorkerCmd::Apply(request));
    }
}

fn worker_loop(rx: Receiver<WorkerCmd>, tx: Sender<WorkerMsg>) {
    while let Ok(command) = rx.recv() {
        let reply = match command {
            WorkerCmd::Overview {
                roots,
                shred,
                request,
            } => WorkerMsg::Overview {
                request,
                result: devtrim::engine::load_overview(&roots, shred)
                    .map_err(|error| format!("{error:#}")),
            },
            WorkerCmd::FreePlan {
                roots,
                target_bytes,
                size_label,
                shred,
                selection_epoch,
            } => WorkerMsg::FreePlan {
                size_label,
                shred,
                selection_epoch,
                result: devtrim::engine::load_free_plan(&roots, target_bytes, shred)
                    .map_err(|error| format!("{error:#}")),
            },
            WorkerCmd::Explain { roots, path } => {
                let result = devtrim::engine::explain_path(&roots, &path)
                    .map_err(|error| format!("{error:#}"));
                WorkerMsg::Explain { path, result }
            }
            WorkerCmd::Explorer(dir) => {
                let result = devtrim::engine::list_directory_entries(&dir)
                    .map_err(|error| format!("{error:#}"));
                WorkerMsg::Explorer { dir, result }
            }
            WorkerCmd::Growth { roots, since_days } => {
                let growth = devtrim::engine::load_growth(&roots, since_days)
                    .map_err(|error| format!("{error:#}"));
                let probe = |(items, errors)| Probe { items, errors };
                WorkerMsg::Growth {
                    growth,
                    snapshots: probe(devtrim::engine::load_snapshots()),
                    suggest: probe(
                        devtrim::engine::load_suggest(&roots, 15)
                            .unwrap_or_else(|error| (Vec::new(), vec![format!("{error:#}")])),
                    ),
                }
            }
            WorkerCmd::Vitals => WorkerMsg::Vitals(devtrim::engine::load_status()),
            WorkerCmd::History(limit) => WorkerMsg::History(
                devtrim::engine::load_history(limit).map_err(|error| format!("{error:#}")),
            ),
            WorkerCmd::Config(roots) => WorkerMsg::Config(
                devtrim::engine::load_config_summary(&roots).map_err(|error| format!("{error:#}")),
            ),
            WorkerCmd::Apply(request) => run_apply_subprocess(&request),
        };
        if tx.send(reply).is_err() {
            break;
        }
    }
}

/// Resolves ONLY the paired `devtrim` CLI binary sitting directly beside
/// `devtrim-desktop` (e.g. inside `Devtrim.app/Contents/MacOS/devtrim`) and
/// verifies the entire ancestor chain from `/` down (no symlinks, ownership-
/// enforcing volumes, zero macOS ACL allow grants, non-writable dirs/leaf).
fn resolve_verified_devtrim_binary() -> Result<PathBuf, String> {
    let exe = std::env::current_exe()
        .map_err(|error| format!("cannot locate current executable: {error}"))?;
    let parent = exe
        .parent()
        .ok_or_else(|| "current executable has no parent directory".to_owned())?;
    let sibling = parent.join("devtrim");
    devtrim::engine::verify_trusted_executable(&sibling).map_err(|error| format!("{error:#}"))?;
    Ok(sibling)
}

/// Builds the exact fixed-argv invocation for a confirmed apply. Exposed for
/// unit testing of the subprocess boundary.
pub fn build_apply_argv(request: &ApplyRequest) -> Vec<String> {
    let mut args = Vec::new();
    match request.operation.as_str() {
        "purge" => args.push("purge".into()),
        "free" => {
            args.push("free".into());
            args.push(
                request
                    .size_arg
                    .clone()
                    .unwrap_or_else(|| "1GiB".to_owned()),
            );
        }
        category => {
            args.push("clean".into());
            args.push(category.to_owned());
        }
    }
    args.push("--apply".into());
    if request.danger >= 9 {
        args.push("--yolo".into());
    } else {
        args.push("-y".into());
    }
    if request.shred {
        args.push("--shred".into());
    }
    args.push("--expect-digest".into());
    args.push(request.plan_digest.clone());
    args.push("--json".into());
    for root in &request.roots {
        args.push("--root".into());
        args.push(root.clone());
    }
    args
}

fn read_capped<R: std::io::Read + Send + 'static>(
    mut stream: R,
) -> std::thread::JoinHandle<Result<Vec<u8>, String>> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        stream
            .by_ref()
            .take(MAX_OUTPUT_BYTES + 1)
            .read_to_end(&mut buf)
            .map_err(|error| format!("cannot read subprocess output: {error}"))?;
        if buf.len() as u64 > MAX_OUTPUT_BYTES {
            return Err(format!(
                "subprocess output exceeded {} byte safety cap",
                MAX_OUTPUT_BYTES
            ));
        }
        Ok(buf)
    })
}

/// What the result dialog says under its summary: the reasons an apply gave,
/// then every item it did not finish, one escaped row each. The CLI prints both after the whole plan,
/// so the start of its raw output would show the plan instead.
pub fn apply_detail(stdout: &str, stderr: &str) -> String {
    #[derive(serde::Deserialize)]
    struct Item {
        path: Option<String>,
        status: String,
        error: Option<String>,
    }
    #[derive(serde::Deserialize)]
    struct Response {
        #[serde(default)]
        results: Vec<Item>,
        errors: Vec<String>,
    }
    let Ok(response) = serde_json::from_str::<Response>(stdout) else {
        return if stderr.is_empty() { stdout } else { stderr }.to_owned();
    };
    let mut lines = response.errors;
    for item in response.results {
        if item.status != "ok" {
            let status = item.status.replace('_', " ");
            let path = item.path.unwrap_or_else(|| "(command)".into());
            let reason = item
                .error
                .map_or_else(String::new, |why| format!(": {why}"));
            lines.push(format!("{status}: {path}{reason}"));
        }
    }
    let rows = lines.iter().map(|line| devtrim::engine::display_text(line));
    rows.collect::<Vec<_>>().join("\n")
}

fn run_apply_subprocess(request: &ApplyRequest) -> WorkerMsg {
    let binary = match resolve_verified_devtrim_binary() {
        Ok(path) => path,
        Err(reason) => {
            return WorkerMsg::ApplyDone {
                operation: request.operation.clone(),
                ok: false,
                summary: format!("Refused to launch devtrim CLI: {reason}"),
                detail: String::new(),
            };
        }
    };
    let argv = build_apply_argv(request);
    let mut command = Command::new(&binary);
    command
        .args(&argv)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            return WorkerMsg::ApplyDone {
                operation: request.operation.clone(),
                ok: false,
                summary: format!("Cannot run {}: {error}", binary.display()),
                detail: String::new(),
            };
        }
    };
    let stdout_handle = child.stdout.take().map(read_capped);
    let stderr_handle = child.stderr.take().map(read_capped);
    let deadline = Instant::now() + MUTATION_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if Instant::now() >= deadline => {
                // Send SIGTERM first so devtrim's own signal handler kills any
                // child Docker/simulator process groups it spawned, then force
                // SIGKILL on the process group after a 3 s grace window.
                let pid_str = child.id().to_string();
                let _ = Command::new("/bin/kill")
                    .args(["-TERM", &pid_str])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
                let mut reaped = false;
                let grace_end = Instant::now() + Duration::from_secs(3);
                while Instant::now() < grace_end {
                    if let Ok(Some(_)) = child.try_wait() {
                        reaped = true;
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                if !reaped {
                    let pgid_arg = format!("-{}", child.id());
                    let _ = Command::new("/bin/kill")
                        .args(["-KILL", &pgid_arg])
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                    let _ = child.kill();
                    let _ = child.wait();
                }
                break Err(format!(
                    "apply timed out after {} s",
                    MUTATION_TIMEOUT.as_secs()
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(error) => break Err(format!("cannot wait for devtrim CLI: {error}")),
        }
    };
    let stdout_bytes = stdout_handle
        .and_then(|handle| handle.join().ok())
        .transpose();
    let stderr_bytes = stderr_handle
        .and_then(|handle| handle.join().ok())
        .transpose();

    match (status, stdout_bytes, stderr_bytes) {
        (Ok(exit), Ok(stdout_opt), Ok(stderr_opt)) => {
            let stdout = String::from_utf8_lossy(&stdout_opt.unwrap_or_default())
                .trim()
                .to_owned();
            let stderr = String::from_utf8_lossy(&stderr_opt.unwrap_or_default())
                .trim()
                .to_owned();
            let ok = exit.success();
            let summary = if ok {
                if request.shred {
                    format!("Applied '{}' permanently.", request.operation)
                } else {
                    // A plan may also hold typed commands (Docker, simulators), which are
                    // permanent, so this does not say everything went to the Trash.
                    format!(
                        "Completed '{}'. Anything moved to the Trash still takes disk space until `devtrim trash-empty`.",
                        request.operation
                    )
                }
            } else {
                format!(
                    "Apply '{}' was refused or failed ({exit}).",
                    request.operation
                )
            };
            let detail = apply_detail(&stdout, &stderr);
            WorkerMsg::ApplyDone {
                operation: request.operation.clone(),
                ok,
                summary,
                detail,
            }
        }
        (Err(reason), _, _) | (_, Err(reason), _) | (_, _, Err(reason)) => WorkerMsg::ApplyDone {
            operation: request.operation.clone(),
            ok: false,
            summary: format!("Apply '{}' failed: {reason}", request.operation),
            detail: String::new(),
        },
    }
}
