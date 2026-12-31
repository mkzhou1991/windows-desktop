//! Error types for the core shell logic.

use std::path::PathBuf;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum ShellError {
    #[error("I/O 错误：{0}")]
    Io(#[from] std::io::Error),

    #[error("无法解析配置 {path}：{source}")]
    ConfigParse {
        path: PathBuf,
        source: serde_json::Error,
    },

    #[error("无法序列化配置：{0}")]
    ConfigSerialize(#[from] serde_json::Error),
}

pub type ShellResult<T> = Result<T, ShellError>;
