//! The cases every adapter must pass (`crates/retinue-agent-core/contract/adapter_contract.rs`).
#[path = "../../retinue-agent-core/contract/adapter_contract.rs"]
#[macro_use]
mod contract;

use contract::{Peer, Rig};
use retinue_agent_core::RuntimeSpec;
use std::{path::{Path, PathBuf}, sync::Arc};

fn runtime(peer: Peer, root: &Path) -> RuntimeSpec {
    let mut args = vec![format!("--fake-audit={}", root.join("argv.jsonl").display())];
    args.push(if peer == Peer::Holds { "--fake-hold-turn" } else { "--fake-reply" }.into());
    RuntimeSpec { runtime_id: "contract".into(), provider: "claude".into(), executable: PathBuf::from(env!("CARGO_BIN_EXE_fake-claude")), args, cwd: None }
}

fn adapter() -> Arc<retinue_adapter_claude::ClaudeAdapter> {
    let root = std::env::temp_dir().join(format!("retinue-claude-contract-{}", uuid::Uuid::new_v4()));
    let system32 = root.join("fake-system/System32");
    std::fs::create_dir_all(&system32).unwrap();
    std::fs::copy(env!("CARGO_BIN_EXE_fake-icacls"), system32.join("icacls.exe")).unwrap();
    Arc::new(retinue_adapter_claude::ClaudeAdapter::with_test_acl_executable(root.join("private-tmp"), root.join("fake-system")))
}

adapter_contract!(Rig { adapter: adapter(), runtime });
