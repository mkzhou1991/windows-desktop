use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Cooperative cancellation flag shared between a task and its worker.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Lifecycle state of a background task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskState {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

impl TaskState {
    /// Numeric code shared with the Slint UI layer.
    pub fn code(self) -> i32 {
        match self {
            TaskState::Queued => 0,
            TaskState::Running => 1,
            TaskState::Done => 2,
            TaskState::Failed => 3,
            TaskState::Cancelled => 4,
        }
    }

    pub fn is_finished(self) -> bool {
        matches!(
            self,
            TaskState::Done | TaskState::Failed | TaskState::Cancelled
        )
    }

    pub fn is_active(self) -> bool {
        matches!(self, TaskState::Queued | TaskState::Running)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_token_is_shared() {
        let token = CancelToken::new();
        let clone = token.clone();
        assert!(!clone.is_cancelled());
        token.cancel();
        assert!(clone.is_cancelled());
    }

    #[test]
    fn state_codes_and_flags() {
        assert_eq!(TaskState::Queued.code(), 0);
        assert_eq!(TaskState::Done.code(), 2);
        assert!(TaskState::Failed.is_finished());
        assert!(!TaskState::Running.is_finished());
        assert!(TaskState::Queued.is_active());
        assert!(!TaskState::Cancelled.is_active());
    }
}
