pub mod http;
pub mod ldap;
pub mod registry;

use async_trait::async_trait;
use rlt::IterInfo;
use std::time::Duration;

use crate::assertion;

/// Re-export response data types from the assertion module.
pub use assertion::{HttpResponseData, LdapEntry, LdapResponseData, ResponseData};

/// Rich result from adapter execution. Contains both basic metrics for rlt
/// AND protocol-specific response data for assertion evaluation.
pub struct AdapterResult {
    pub duration: Duration,
    pub bytes: u64,
    pub items: u64,
    /// Full response data for assertions. None when no assertions are configured.
    pub response_data: Option<ResponseData>,
}

/// The core protocol adapter trait.
#[async_trait]
pub trait ProtocolAdapter: Clone + Send + Sync + 'static {
    type WorkerState: Send + 'static;

    fn protocol_name(&self) -> &str;

    fn capture_response_data(&self) -> bool;

    async fn setup_worker(&self, worker_id: u32) -> anyhow::Result<Self::WorkerState>;

    async fn execute(
        &self,
        state: &mut Self::WorkerState,
        info: &IterInfo,
    ) -> anyhow::Result<AdapterResult>;

    async fn teardown_worker(&self, _state: Self::WorkerState) -> anyhow::Result<()> {
        Ok(())
    }
}
