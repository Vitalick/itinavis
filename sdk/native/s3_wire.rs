use crate::Config;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

#[derive(Deserialize, Serialize)]
pub enum Command {
    New {
        access: Zeroizing<String>,
        secret: Zeroizing<String>,
        token: Option<Zeroizing<String>>,
    },
    Environment,
    Profile(String),
    ProfileNames,
    Browse(Config),
    List(Option<String>),
    Connect(Config, String),
}
