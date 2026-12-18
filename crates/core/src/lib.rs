//! Gedeelde domeinlogica van LabPilot, onafhankelijk van de server en providers.

use std::{error::Error, fmt, future::Future};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostStatus {
    pub hostname: String,
    pub uptime_seconds: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManagementAction {
    CheckHealth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionResult {
    Healthy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderError {
    Unreachable,
    ActionFailed,
}

impl fmt::Display for ProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unreachable => "host onbereikbaar",
            Self::ActionFailed => "beheeractie mislukt",
        })
    }
}

impl Error for ProviderError {}

/// Toegang tot één beheerde host. Implementeer beide methoden als `async fn`
/// en vertaal providerspecifieke fouten naar [`ProviderError`].
///
/// ```
/// use labpilot_core::{ActionResult, ManagementAction, Provider, ProviderError};
///
/// async fn controleer(provider: &impl Provider) -> Result<ActionResult, ProviderError> {
///     let status = provider.status().await?;
///     println!("Gezondheidscontrole voor {}", status.hostname);
///     provider.execute(ManagementAction::CheckHealth).await
/// }
/// ```
pub trait Provider: Send + Sync {
    fn status(&self) -> impl Future<Output = Result<HostStatus, ProviderError>> + Send;
    fn execute(
        &self,
        action: ManagementAction,
    ) -> impl Future<Output = Result<ActionResult, ProviderError>> + Send;
}
