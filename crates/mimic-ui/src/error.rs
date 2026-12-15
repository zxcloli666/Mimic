use mimic_core::CoreError;
use mimic_launcher::LaunchError;
use mimic_store::StoreError;
use mimic_vault::VaultError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum UiError {
    #[error("Ошибка данных: {0}")]
    Core(#[from] CoreError),
    #[error("Ошибка хранилища: {0}")]
    Store(#[from] StoreError),
    #[error("Ошибка запуска браузера: {0}")]
    Launch(#[from] LaunchError),
    #[error("Ошибка хранилища паролей: {0}")]
    Vault(#[from] VaultError),
    #[error("Некорректный JSON-запрос: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Объект не найден: {0}")]
    NotFound(String),
    #[error("Некорректный запрос: {0}")]
    InvalidRequest(String),
}
