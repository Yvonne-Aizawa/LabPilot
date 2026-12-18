use labpilot_core::{ActionResult, HostStatus, ManagementAction, Provider, ProviderError};
use labpilot_providers::{Scenario, SimulatedProvider};

async fn inspect(
    provider: &impl Provider,
) -> (
    Result<HostStatus, ProviderError>,
    Result<ActionResult, ProviderError>,
) {
    (
        provider.status().await,
        provider.execute(ManagementAction::CheckHealth).await,
    )
}

#[tokio::test]
async fn caller_receives_repeatable_status_and_action_outcomes() {
    let reachable = Ok(HostStatus {
        hostname: "simulated-host".into(),
        uptime_seconds: 3600,
    });
    let cases = [
        (
            Scenario::Success,
            (reachable.clone(), Ok(ActionResult::Healthy)),
        ),
        (
            Scenario::ActionFailed,
            (reachable, Err(ProviderError::ActionFailed)),
        ),
        (
            Scenario::Unreachable,
            (
                Err(ProviderError::Unreachable),
                Err(ProviderError::Unreachable),
            ),
        ),
    ];
    for (scenario, expected) in cases {
        let provider = SimulatedProvider::new(scenario);
        for _ in 0..2 {
            assert_eq!(inspect(&provider).await, expected, "{scenario:?}");
        }
    }
}
