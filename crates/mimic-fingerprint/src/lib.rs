pub mod chromium_bundle;
mod chromium_newtab;
mod chromium_rules;
mod chromium_vault;
pub mod firefox_bundle;
pub mod headers;
pub mod js_generator;
mod js_graphics;
mod js_intl_rtc;
mod js_navigator;
mod js_rtc_worker;

pub use chromium_bundle::{write_chromium_bundle, write_chromium_bundle_with_vault};
pub use firefox_bundle::write_firefox_bundle;
pub use headers::HeaderProfile;
pub use js_generator::{generate_fingerprint_script, generate_worker_preamble};
pub use mimic_core::HttpHeaderNormalizer;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum FingerprintError {
    #[error("filesystem error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("core validation error: {0}")]
    Core(#[from] mimic_core::CoreError),
}
