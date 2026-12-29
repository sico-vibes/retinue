//! The cases every adapter must pass (`crates/retinue-agent-core/contract/adapter_contract.rs`).
#[path = "../../retinue-agent-core/contract/adapter_contract.rs"]
#[macro_use]
mod contract;

use contract::{Peer, Rig};
use retinue_agent_core::RuntimeSpec;
use std::{path::{Path, PathBuf}, sync::Arc};

fn runtime(peer: Peer, _root: &Path) -> RuntimeSpec {
    let program = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fake-acp-agent.mjs");
    let mode = if peer == Peer::Holds { "cancel" } else { "success" };
    RuntimeSpec { runtime_id: "contract".into(), provider: "opencode".into(), executable: PathBuf::from("node"), args: vec![program.to_string_lossy().into_owned(), mode.into()], cwd: None }
}

adapter_contract!(Rig { adapter: Arc::new(retinue_adapter_acp::AcpAdapter::default()), runtime });
