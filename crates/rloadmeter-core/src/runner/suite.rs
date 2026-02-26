use anyhow::Result;
use async_trait::async_trait;
use rlt::{BenchSuite, IterInfo, IterReport};

use crate::adapter::registry::{AdapterCallbacks, ErasedWorkerState};

/// The struct that rlt sees. Implements BenchSuite.
/// Uses type-erased callbacks so we don't need to be generic over the adapter type.
#[derive(Clone)]
pub struct DynamicBenchSuite {
    pub callbacks: AdapterCallbacks,
}

#[async_trait]
impl BenchSuite for DynamicBenchSuite {
    type WorkerState = ErasedWorkerState;

    async fn state(&self, worker_id: u32) -> Result<Self::WorkerState> {
        (self.callbacks.setup_worker)(worker_id).await
    }

    async fn bench(
        &mut self,
        state: &mut Self::WorkerState,
        info: &IterInfo,
    ) -> Result<IterReport> {
        // Take ownership of state temporarily for the callback,
        // then put it back. Use a placeholder Box<()>.
        let taken = std::mem::replace(state, Box::new(()));
        let (returned_state, report) = (self.callbacks.execute)(taken, info.clone()).await?;
        *state = returned_state;
        Ok(report)
    }

    async fn teardown(self, state: Self::WorkerState, _info: IterInfo) -> Result<()> {
        (self.callbacks.teardown)(state).await
    }
}
