use super::{Agent, AgentClient, AgentConnector, ConnectError, LocalAgent};

pub(super) struct Connector;

impl AgentConnector for Connector {
    async fn connect(choice: Agent) -> Result<LocalAgent, ConnectError> {
        Ok(match choice {
            Agent::OpenSsh => AgentClient::connect_named_pipe(r"\\.\pipe\openssh-ssh-agent")
                .await?
                .dynamic(),
            Agent::Pageant => AgentClient::connect_pageant().await?.dynamic(),
        })
    }
}
