//! The agent type is part of the persisted profile, even when unavailable locally.
use super::{
    Agent, ConnectError,
    keys::agent::client::{AgentClient, AgentStream},
};

pub(super) mod manage;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;
#[cfg(unix)]
use unix::Connector;
#[cfg(windows)]
use windows::Connector;

pub(super) type LocalAgent = AgentClient<Box<dyn AgentStream + Send + Unpin>>;

trait AgentConnector {
    async fn connect(choice: Agent) -> Result<LocalAgent, ConnectError>;
}

pub(super) async fn connect(choice: Agent) -> Result<LocalAgent, ConnectError> {
    Connector::connect(choice).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn unavailable_agents_are_reported_without_fallback() {
        assert!(Agent::OpenSsh.is_supported());
        assert_eq!(Agent::Pageant.is_supported(), cfg!(windows));
        for agent in [Agent::OpenSsh, Agent::Pageant] {
            if !agent.is_supported() {
                assert!(
                    matches!(connect(agent).await, Err(ConnectError::Io(e)) if e.kind() == std::io::ErrorKind::Unsupported)
                );
            }
        }
    }
}
