pub mod assets;
pub mod controller;
mod controller_ops;
mod controller_vault;
pub mod dto;
pub mod error;
pub mod protocol;

pub use assets::{
    APP_JS, COMPONENTS_CSS, EDITOR_MODAL_JS, ICONS_JS, INDEX_HTML_TEMPLATE, IPC_JS, LAYOUT_CSS,
    MODAL_CSS, PROFILES_VIEW_JS, PROXIES_VIEW_JS, SIDEBAR_JS, STATE_JS, TOKENS_CSS, VAULT_VIEW_JS,
    render_index_html,
};
pub use controller::UiController;
pub use dto::{
    GeneratedPasswordInfo, ImportProxiesResult, ListProfilesResult, ProfileListItem,
    ProxyCheckInfo, ProxyParseInfo, RuntimeStatusInfo, VaultImportResult,
};
pub use error::UiError;
pub use protocol::{UiPayload, UiRequest, UiRequestEnvelope, UiResponse};
