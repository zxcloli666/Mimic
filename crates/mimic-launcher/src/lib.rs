pub mod command_builder;
pub mod error;
pub mod manager;
pub mod profile_prefs;
pub mod runtime;
mod session;

#[cfg(test)]
mod tests_cdp;
#[cfg(test)]
mod tests_manager;
#[cfg(test)]
mod tests_runtime;
#[cfg(test)]
mod tests_sandbox;

pub use command_builder::{LaunchSpec, build_launch_spec, build_launch_spec_with_cdp};
pub use error::LaunchError;
pub use manager::{LaunchManager, LaunchOptions, SessionInfo};
pub use profile_prefs::{prepare_profile_dir, prepare_profile_sandbox};
pub use runtime::{
    LINUX_RELEASES_URL, MACOS_RELEASES_URL, ManagedBinary, RuntimeKind, RuntimeManager,
    RuntimePlatform, RuntimeProgress, RuntimeStatus, WINDOWS_RELEASES_URL, effective_tls_mitm,
    resolve_app_bundle_binary,
};
