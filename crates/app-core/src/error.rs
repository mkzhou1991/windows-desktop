use std::path::PathBuf;

use thiserror::Error;

/// Unified error type for the core application layer.
#[derive(Debug, Error)]
pub enum AppError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("configuration error at {path}: {message}")]
    Config { path: PathBuf, message: String },

    #[error("task error: {0}")]
    Task(String),

    #[error("{0}")]
    Other(String),
}

impl AppError {
    /// A short, user-facing message that is safe to show in the UI.
    pub fn user_message(&self) -> String {
        match self {
            AppError::Io(err) => format!("文件读写失败：{err}"),
            AppError::Json(_) => "配置文件格式错误，已尝试恢复默认配置".to_string(),
            AppError::Config { message, .. } => format!("配置错误：{message}"),
            AppError::Task(msg) => format!("任务失败：{msg}"),
            AppError::Other(msg) => msg.clone(),
        }
    }
}

pub type AppResult<T> = Result<T, AppError>;
