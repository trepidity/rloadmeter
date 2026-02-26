//! Example: Custom protocol adapter for rLoadMeter.
//!
//! This demonstrates how to implement a custom `ProtocolAdapter` that can be
//! used with rLoadMeter's benchmarking infrastructure. This example creates a
//! simple "echo" adapter that measures the latency of a no-op operation.
//!
//! To use a custom adapter in production, you would:
//! 1. Depend on `rloadmeter-core`
//! 2. Implement the `ProtocolAdapter` trait for your protocol
//! 3. Register it and run via `rlt::cli::run()`

use std::time::Duration;

use async_trait::async_trait;
use rloadmeter_core::adapter::{AdapterResult, ProtocolAdapter};
use rlt::IterInfo;

/// A custom "echo" adapter that just measures overhead.
#[derive(Clone)]
struct EchoAdapter {
    message: String,
}

struct EchoWorkerState {
    worker_id: u32,
}

#[async_trait]
impl ProtocolAdapter for EchoAdapter {
    type WorkerState = EchoWorkerState;

    fn protocol_name(&self) -> &str {
        "echo"
    }

    fn capture_response_data(&self) -> bool {
        false
    }

    async fn setup_worker(&self, worker_id: u32) -> anyhow::Result<Self::WorkerState> {
        println!("Worker {} starting with message: {}", worker_id, self.message);
        Ok(EchoWorkerState { worker_id })
    }

    async fn execute(
        &self,
        state: &mut Self::WorkerState,
        _info: &IterInfo,
    ) -> anyhow::Result<AdapterResult> {
        let start = tokio::time::Instant::now();

        // Your custom protocol logic goes here.
        // This example just does a small sleep to simulate work.
        tokio::time::sleep(Duration::from_micros(100)).await;

        let duration = start.elapsed();

        Ok(AdapterResult {
            duration,
            bytes: self.message.len() as u64,
            items: 1,
            response_data: None,
        })
    }

    async fn teardown_worker(&self, state: Self::WorkerState) -> anyhow::Result<()> {
        println!("Worker {} shutting down", state.worker_id);
        Ok(())
    }
}

fn main() {
    println!(
        "This is an example showing how to implement a custom ProtocolAdapter.\n\
         See the source code in examples/custom_adapter/src/main.rs for details.\n\n\
         To build a real custom adapter:\n\
         1. Add rloadmeter-core as a dependency\n\
         2. Implement the ProtocolAdapter trait\n\
         3. Use rloadmeter-core's registry to erase the adapter type\n\
         4. Run via rlt::cli::run()"
    );
}
