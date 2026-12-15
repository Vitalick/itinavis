//! Optional treemap layout and external directory inventory adapter.
include!("../../../plugins/modules/analysis.rs");

#[path = "../../../sdk/native/analysis.rs"]
pub mod api;
mod command;
#[path = "../../../sdk/native/analysis_export.rs"]
pub mod export;
mod layout;
