use super::{Agent, AgentClient, AgentConnector, ConnectError, LocalAgent};
use std::io;

pub(super) struct Connector;

impl AgentConnector for Connector {
    async fn connect(choice: Agent) -> Result<LocalAgent, ConnectError> {
        match choice {
            Agent::OpenSsh => Ok(AgentClient::connect_env().await?.dynamic()),
            Agent::Pageant => Err(io::Error::from(io::ErrorKind::Unsupported).into()),
        }
    }
}
