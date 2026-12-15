use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

#[derive(Deserialize, Serialize)]
pub enum Command {
    Connect {
        url: String,
        user: String,
        password: Zeroizing<String>,
        account: Zeroizing<String>,
        read_only: bool,
    },
    Open {
        url: String,
        user: String,
        password: Zeroizing<String>,
        account: Zeroizing<String>,
        offset: u64,
    },
}
