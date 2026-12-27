//! The cases every adapter must pass (`crates/retinue-agent-core/contract/adapter_contract.rs`).
#[path = "../../retinue-agent-core/contract/adapter_contract.rs"]
#[macro_use]
mod contract;

use contract::{Peer, Rig};
use retinue_agent_core::RuntimeSpec;
use std::{path::{Path, PathBuf}, sync::Arc};

fn runtime(peer: Peer, root: &Path) -> RuntimeSpec {
    let mode = if peer == Peer::Holds { "stall" } else { "" };
    let args = ["--record".to_owned(), root.join("rpc.jsonl").to_string_lossy().into_owned(), "--mode".to_owned(), mode.to_owned()].to_vec();
    RuntimeSpec { runtime_id: "contract".into(), provider: "codex".into(), executable: PathBuf::from(env!("CARGO_BIN_EXE_fake_codex_server")), args, cwd: Some(root.to_path_buf()) }
}

adapter_contract!(Rig { adapter: Arc::new(retinue_adapter_codex::CodexAdapter::default()), runtime });
