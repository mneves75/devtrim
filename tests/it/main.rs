//! Every integration test, as one program: a build links it once. Each module
//! starts the real devtrim in a disposable home, through `support`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test assertions fail by panicking"
)]

mod app_storage;
mod cli;
mod dashboard;
mod desktop_text;
mod eval_mcp_config;
mod eval_poo_features;
mod eval_reports;
mod eval_review;
mod eval_safety;
mod eval_system;
mod evals;
mod lockfiles;
mod support;
