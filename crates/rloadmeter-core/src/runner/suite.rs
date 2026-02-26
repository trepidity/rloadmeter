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
        (self.callbacks.execute)(state, info.clone()).await
    }

    async fn teardown(self, state: Self::WorkerState, _info: IterInfo) -> Result<()> {
        (self.callbacks.teardown)(state).await
    }
}
