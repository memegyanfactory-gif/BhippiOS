//! Prints what agent detection finds on this PC and how long it takes:
//! `cargo run -p bhippi-adapters --example detect`.

use std::sync::Arc;
use std::time::Instant;

use bhippi_adapters::{AcpAdapter, ClaudeAdapter, CodexAdapter, builtin_acp_agents};
use bhippi_protocol::AgentAdapter;

fn main() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime");
    let mut adapters: Vec<Arc<dyn AgentAdapter>> =
        vec![Arc::new(ClaudeAdapter::new()), Arc::new(CodexAdapter::new())];
    adapters.extend(
        builtin_acp_agents()
            .into_iter()
            .map(|config| Arc::new(AcpAdapter::new(config)) as Arc<dyn AgentAdapter>),
    );
    runtime.block_on(async {
        for adapter in adapters {
            let started = Instant::now();
            let install = adapter.detect().await;
            println!("{}: {:?} in {:.1?}", adapter.id(), install, started.elapsed());
        }
    });
}
