use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use crate::hash::{hash_file, HashAlgorithm, HashError};
use crate::task::{CancelToken, TaskState};

/// Immutable snapshot of one hashing task, safe to hand to the UI layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskSnapshot {
    pub id: u64,
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub algorithm: HashAlgorithm,
    pub state: TaskState,
    pub processed: u64,
    pub hex: Option<String>,
    pub error: Option<String>,
    pub elapsed_ms: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TaskSummary {
    pub total: usize,
    pub queued: usize,
    pub running: usize,
    pub done: usize,
    pub failed: usize,
    pub cancelled: usize,
}

impl TaskSummary {
    pub fn active(&self) -> usize {
        self.queued + self.running
    }
}

struct Entry {
    snapshot: TaskSnapshot,
    cancel: CancelToken,
}

struct State {
    tasks: Vec<Entry>,
    queue: VecDeque<u64>,
    shutdown: bool,
}

struct Inner {
    state: Mutex<State>,
    available: Condvar,
    next_id: AtomicU64,
}

struct Job {
    id: u64,
    path: PathBuf,
    algorithm: HashAlgorithm,
    cancel: CancelToken,
}

/// Background file hashing service: accepts files, hashes them on a small
/// worker pool, supports cancellation and exposes lock-protected snapshots.
///
/// Progress updates mutate the shared state in place; the UI layer pulls
/// [`HashService::snapshot`] at a throttled rate (see `crate::throttle`), which
/// naturally coalesces high-frequency progress updates.
pub struct HashService {
    inner: Arc<Inner>,
    workers: Mutex<Vec<JoinHandle<()>>>,
}

impl HashService {
    pub fn new() -> Self {
        Self::with_workers(default_workers())
    }

    pub fn with_workers(worker_count: usize) -> Self {
        let inner = Arc::new(Inner {
            state: Mutex::new(State {
                tasks: Vec::new(),
                queue: VecDeque::new(),
                shutdown: false,
            }),
            available: Condvar::new(),
            next_id: AtomicU64::new(1),
        });
        let mut workers = Vec::with_capacity(worker_count);
        for index in 0..worker_count.max(1) {
            let inner_clone = Arc::clone(&inner);
            let handle = thread::Builder::new()
                .name(format!("hash-worker-{index}"))
                .spawn(move || worker_loop(inner_clone))
                .expect("failed to spawn hash worker");
            workers.push(handle);
        }
        Self {
            inner,
            workers: Mutex::new(workers),
        }
    }

    /// Queue files for hashing. Returns the assigned task ids in input order.
    pub fn add_files(&self, paths: &[PathBuf], algorithm: HashAlgorithm) -> Vec<u64> {
        let mut state = self.lock_state();
        let mut ids = Vec::with_capacity(paths.len());
        for path in paths {
            let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
            state.tasks.push(Entry {
                snapshot: TaskSnapshot {
                    id,
                    name,
                    path: path.clone(),
                    size,
                    algorithm,
                    state: TaskState::Queued,
                    processed: 0,
                    hex: None,
                    error: None,
                    elapsed_ms: None,
                },
                cancel: CancelToken::new(),
            });
            state.queue.push_back(id);
            ids.push(id);
        }
        drop(state);
        if !ids.is_empty() {
            self.inner.available.notify_all();
        }
        tracing::debug!(count = ids.len(), ?algorithm, "queued hash tasks");
        ids
    }

    /// Cancel one task (immediately if queued, cooperatively if running).
    pub fn cancel(&self, id: u64) {
        let mut state = self.lock_state();
        if let Some(entry) = state.tasks.iter_mut().find(|e| e.snapshot.id == id) {
            match entry.snapshot.state {
                TaskState::Queued => entry.snapshot.state = TaskState::Cancelled,
                TaskState::Running => entry.cancel.cancel(),
                _ => {}
            }
        }
    }

    /// Cancel every active task.
    pub fn cancel_all(&self) {
        let mut state = self.lock_state();
        for entry in &mut state.tasks {
            match entry.snapshot.state {
                TaskState::Queued => entry.snapshot.state = TaskState::Cancelled,
                TaskState::Running => entry.cancel.cancel(),
                _ => {}
            }
        }
        state.queue.clear();
    }

    /// Remove finished tasks (done, failed, cancelled) from the list.
    pub fn clear_finished(&self) {
        let mut state = self.lock_state();
        state.tasks.retain(|e| !e.snapshot.state.is_finished());
    }

    /// Whether at least one task is queued or running.
    pub fn has_active_tasks(&self) -> bool {
        let state = self.lock_state();
        state.tasks.iter().any(|e| e.snapshot.state.is_active())
    }

    /// Clone the current task list and summary.
    pub fn snapshot(&self) -> (Vec<TaskSnapshot>, TaskSummary) {
        let state = self.lock_state();
        let snapshots: Vec<TaskSnapshot> = state.tasks.iter().map(|e| e.snapshot.clone()).collect();
        let mut summary = TaskSummary {
            total: snapshots.len(),
            ..TaskSummary::default()
        };
        for task in &snapshots {
            match task.state {
                TaskState::Queued => summary.queued += 1,
                TaskState::Running => summary.running += 1,
                TaskState::Done => summary.done += 1,
                TaskState::Failed => summary.failed += 1,
                TaskState::Cancelled => summary.cancelled += 1,
            }
        }
        (snapshots, summary)
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, State> {
        self.inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Default for HashService {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for HashService {
    fn drop(&mut self) {
        {
            let mut state = self.lock_state();
            state.shutdown = true;
            for entry in &mut state.tasks {
                if entry.snapshot.state == TaskState::Queued {
                    entry.snapshot.state = TaskState::Cancelled;
                } else if entry.snapshot.state == TaskState::Running {
                    entry.cancel.cancel();
                }
            }
            state.queue.clear();
        }
        self.inner.available.notify_all();
        if let Ok(mut workers) = self.workers.lock() {
            for handle in workers.drain(..) {
                let _ = handle.join();
            }
        }
    }
}

fn default_workers() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get().clamp(1, 3))
        .unwrap_or(2)
}

fn worker_loop(inner: Arc<Inner>) {
    loop {
        let Some(job) = next_job(&inner) else {
            return;
        };

        let progress_inner = Arc::clone(&inner);
        let job_id = job.id;
        let result = hash_file(
            &job.path,
            job.algorithm,
            Some(&job.cancel),
            |processed, _total| {
                let mut state = progress_inner
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if let Some(entry) = state.tasks.iter_mut().find(|e| e.snapshot.id == job_id) {
                    entry.snapshot.processed = processed;
                }
            },
        );

        let mut state = inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(entry) = state.tasks.iter_mut().find(|e| e.snapshot.id == job.id) else {
            continue;
        };
        match result {
            Ok(outcome) => {
                entry.snapshot.processed = outcome.bytes;
                entry.snapshot.hex = Some(outcome.hex);
                entry.snapshot.elapsed_ms = Some(outcome.elapsed_ms);
                entry.snapshot.state = TaskState::Done;
            }
            Err(HashError::Cancelled) => {
                entry.snapshot.state = TaskState::Cancelled;
            }
            Err(HashError::Io(err)) => {
                entry.snapshot.state = TaskState::Failed;
                entry.snapshot.error = Some(err.to_string());
            }
        }
    }
}

fn next_job(inner: &Arc<Inner>) -> Option<Job> {
    let mut state = inner
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    loop {
        if state.shutdown {
            return None;
        }
        if let Some(id) = state.queue.pop_front() {
            if let Some(entry) = state.tasks.iter_mut().find(|e| e.snapshot.id == id) {
                if entry.snapshot.state == TaskState::Queued {
                    entry.snapshot.state = TaskState::Running;
                    entry.snapshot.processed = 0;
                    return Some(Job {
                        id,
                        path: entry.snapshot.path.clone(),
                        algorithm: entry.snapshot.algorithm,
                        cancel: entry.cancel.clone(),
                    });
                }
            }
            continue;
        }
        state = inner
            .available
            .wait(state)
            .unwrap_or_else(|poisoned| poisoned.into_inner());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::hash_bytes;
    use std::time::{Duration, Instant};

    fn wait_until_idle(service: &HashService, timeout: Duration) -> TaskSummary {
        let deadline = Instant::now() + timeout;
        loop {
            let (_, summary) = service.snapshot();
            if summary.active() == 0 || Instant::now() >= deadline {
                return summary;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn hashes_files_and_reports_summary() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.txt");
        let b = dir.path().join("b.txt");
        std::fs::write(&a, b"alpha").unwrap();
        std::fs::write(&b, b"beta").unwrap();

        let service = HashService::with_workers(2);
        let ids = service.add_files(&[a.clone(), b.clone()], HashAlgorithm::Sha256);
        assert_eq!(ids.len(), 2);

        let summary = wait_until_idle(&service, Duration::from_secs(5));
        assert_eq!(summary.total, 2);
        assert_eq!(summary.done, 2);
        assert_eq!(summary.active(), 0);

        let (tasks, _) = service.snapshot();
        assert_eq!(
            tasks[0].hex.as_deref(),
            Some(hash_bytes(b"alpha", HashAlgorithm::Sha256).as_str())
        );
        assert_eq!(
            tasks[1].hex.as_deref(),
            Some(hash_bytes(b"beta", HashAlgorithm::Sha256).as_str())
        );
        assert!(tasks.iter().all(|t| t.elapsed_ms.is_some()));
    }

    #[test]
    fn cancels_queued_and_running_tasks() {
        let dir = tempfile::tempdir().unwrap();
        let paths: Vec<PathBuf> = (0..3)
            .map(|i| {
                let p = dir.path().join(format!("file-{i}.bin"));
                std::fs::write(&p, vec![7u8; 1024 * 1024]).unwrap();
                p
            })
            .collect();

        let service = HashService::with_workers(1);
        let ids = service.add_files(&paths, HashAlgorithm::Sha256);
        service.cancel(ids[1]);
        service.cancel(ids[2]);

        let summary = wait_until_idle(&service, Duration::from_secs(10));
        assert_eq!(summary.done, 1);
        assert_eq!(summary.cancelled, 2);
    }

    #[test]
    fn clear_finished_keeps_active_tasks_only() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.txt");
        std::fs::write(&a, b"data").unwrap();
        let service = HashService::with_workers(1);
        service.add_files(&[a], HashAlgorithm::Md5);
        wait_until_idle(&service, Duration::from_secs(5));

        service.clear_finished();
        let (tasks, summary) = service.snapshot();
        assert!(tasks.is_empty());
        assert_eq!(summary.total, 0);
    }

    #[test]
    fn missing_file_is_reported_as_failed() {
        let dir = tempfile::tempdir().unwrap();
        let service = HashService::with_workers(1);
        service.add_files(&[dir.path().join("ghost.bin")], HashAlgorithm::Sha1);
        let summary = wait_until_idle(&service, Duration::from_secs(5));
        assert_eq!(summary.failed, 1);
        let (tasks, _) = service.snapshot();
        assert!(tasks[0].error.is_some());
    }
}
