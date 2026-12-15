use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

#[derive(Deserialize, Serialize)]
pub enum Command {
    Connect {
        url: String,
        user: String,
        password: Zeroizing<String>,
        read_only: bool,
        resource: bool,
    },
    Methods {
        url: String,
        user: String,
        password: Zeroizing<String>,
    },
}
