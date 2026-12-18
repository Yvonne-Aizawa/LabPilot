//! Concrete koppelingen met systemen die LabPilot beheert.

use labpilot_core::{ActionResult, HostStatus, ManagementAction, Provider, ProviderError};

/// Gedrag van de fictieve host bij elke aanroep.
#[derive(Debug, Clone, Copy)]
pub enum Scenario {
    Success,
    Unreachable,
    ActionFailed,
}

pub struct SimulatedProvider {
    scenario: Scenario,
}

impl SimulatedProvider {
    pub fn new(scenario: Scenario) -> Self {
        Self { scenario }
    }
}

impl Provider for SimulatedProvider {
    async fn status(&self) -> Result<HostStatus, ProviderError> {
        match self.scenario {
            Scenario::Unreachable => Err(ProviderError::Unreachable),
            Scenario::Success | Scenario::ActionFailed => Ok(HostStatus {
                hostname: "simulated-host".into(),
                uptime_seconds: 3600,
            }),
        }
    }

    async fn execute(&self, action: ManagementAction) -> Result<ActionResult, ProviderError> {
        match self.scenario {
            Scenario::Unreachable => Err(ProviderError::Unreachable),
            Scenario::ActionFailed => Err(ProviderError::ActionFailed),
            Scenario::Success => match action {
                ManagementAction::CheckHealth => Ok(ActionResult::Healthy),
            },
        }
    }
}
