use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::time::{Duration, Instant};

use md5::Md5;
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::task::CancelToken;

const BUFFER_SIZE: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum HashAlgorithm {
    #[default]
    Sha256,
    Sha1,
    Md5,
}

impl HashAlgorithm {
    pub fn label(self) -> &'static str {
        match self {
            HashAlgorithm::Sha256 => "SHA-256",
            HashAlgorithm::Sha1 => "SHA-1",
            HashAlgorithm::Md5 => "MD5",
        }
    }

    pub fn code(self) -> i32 {
        match self {
            HashAlgorithm::Sha256 => 0,
            HashAlgorithm::Sha1 => 1,
            HashAlgorithm::Md5 => 2,
        }
    }

    pub fn from_code(code: i32) -> Self {
        match code {
            1 => HashAlgorithm::Sha1,
            2 => HashAlgorithm::Md5,
            _ => HashAlgorithm::Sha256,
        }
    }

    /// All algorithms in UI order.
    pub const ALL: [HashAlgorithm; 3] = [
        HashAlgorithm::Sha256,
        HashAlgorithm::Sha1,
        HashAlgorithm::Md5,
    ];
}

#[derive(Debug, Error)]
pub enum HashError {
    #[error("task cancelled")]
    Cancelled,
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HashOutcome {
    pub hex: String,
    pub bytes: u64,
    pub elapsed_ms: u64,
    pub algorithm: HashAlgorithm,
}

/// Hash a file in streaming fashion (constant memory), reporting progress as
/// `(processed_bytes, total_bytes)` and honoring cooperative cancellation.
pub fn hash_file<F>(
    path: &Path,
    algorithm: HashAlgorithm,
    cancel: Option<&CancelToken>,
    mut progress: F,
) -> Result<HashOutcome, HashError>
where
    F: FnMut(u64, u64),
{
    let started = Instant::now();
    let file = File::open(path)?;
    let total = file.metadata().map(|m| m.len()).unwrap_or(0);
    let outcome = match algorithm {
        HashAlgorithm::Sha256 => run_digest::<Sha256, _, _>(file, total, cancel, &mut progress)?,
        HashAlgorithm::Sha1 => run_digest::<Sha1, _, _>(file, total, cancel, &mut progress)?,
        HashAlgorithm::Md5 => run_digest::<Md5, _, _>(file, total, cancel, &mut progress)?,
    };
    Ok(HashOutcome {
        hex: outcome,
        bytes: total,
        elapsed_ms: started.elapsed().as_millis() as u64,
        algorithm,
    })
}

fn run_digest<D, R, F>(
    mut reader: R,
    total: u64,
    cancel: Option<&CancelToken>,
    progress: &mut F,
) -> Result<String, HashError>
where
    D: Digest,
    R: Read,
    F: FnMut(u64, u64),
{
    let mut hasher = D::new();
    let mut buffer = vec![0u8; BUFFER_SIZE];
    let mut processed: u64 = 0;

    loop {
        if cancel.is_some_and(CancelToken::is_cancelled) {
            return Err(HashError::Cancelled);
        }
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        processed += read as u64;
        progress(processed, total);
    }

    if cancel.is_some_and(CancelToken::is_cancelled) {
        return Err(HashError::Cancelled);
    }

    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest.iter() {
        write!(&mut hex, "{byte:02x}").expect("writing to String cannot fail");
    }
    Ok(hex)
}

/// Hash bytes from memory (convenience helper; mainly useful for tests).
pub fn hash_bytes(data: &[u8], algorithm: HashAlgorithm) -> String {
    macro_rules! digest_hex {
        ($ty:ty) => {{
            let mut hasher = <$ty>::new();
            hasher.update(data);
            let digest = hasher.finalize();
            let mut hex = String::with_capacity(digest.len() * 2);
            for byte in digest.iter() {
                write!(&mut hex, "{byte:02x}").expect("writing to String cannot fail");
            }
            hex
        }};
    }
    match algorithm {
        HashAlgorithm::Sha256 => digest_hex!(Sha256),
        HashAlgorithm::Sha1 => digest_hex!(Sha1),
        HashAlgorithm::Md5 => digest_hex!(Md5),
    }
}

/// Format an elapsed duration in milliseconds as a compact human string.
pub fn format_duration(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else if ms < 60_000 {
        format!("{:.2} s", ms as f64 / 1000.0)
    } else {
        let secs = ms / 1000;
        format!("{} 分 {} 秒", secs / 60, secs % 60)
    }
}

/// Convenience wrapper that runs a closure with a tiny sleep, used by tests to
/// keep timing-dependent checks readable.
#[doc(hidden)]
pub fn sleep_briefly() {
    std::thread::sleep(Duration::from_millis(10));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_vectors() {
        // "abc"
        assert_eq!(
            hash_bytes(b"abc", HashAlgorithm::Sha256),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hash_bytes(b"abc", HashAlgorithm::Sha1),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(
            hash_bytes(b"abc", HashAlgorithm::Md5),
            "900150983cd24fb0d6963f7d28e17f72"
        );
    }

    #[test]
    fn hash_file_matches_memory_hash_and_reports_progress() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.bin");
        // Larger than the internal buffer to exercise multiple chunks.
        let data: Vec<u8> = (0..(2 * BUFFER_SIZE + 123))
            .map(|i| (i % 251) as u8)
            .collect();
        std::fs::write(&path, &data).unwrap();

        let mut updates = Vec::new();
        let outcome = hash_file(&path, HashAlgorithm::Sha256, None, |processed, total| {
            updates.push((processed, total));
        })
        .unwrap();

        assert_eq!(outcome.hex, hash_bytes(&data, HashAlgorithm::Sha256));
        assert_eq!(outcome.bytes, data.len() as u64);
        assert!(updates.len() >= 3);
        assert_eq!(updates.last().unwrap().0, data.len() as u64);
        assert!(updates.windows(2).all(|w| w[0].0 <= w[1].0));
    }

    #[test]
    fn pre_cancelled_token_aborts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.bin");
        std::fs::write(&path, b"hello").unwrap();
        let token = CancelToken::new();
        token.cancel();
        let err = hash_file(&path, HashAlgorithm::Sha256, Some(&token), |_, _| {}).unwrap_err();
        assert!(matches!(err, HashError::Cancelled));
    }

    #[test]
    fn missing_file_returns_io_error() {
        let dir = tempfile::tempdir().unwrap();
        let err = hash_file(
            &dir.path().join("missing.bin"),
            HashAlgorithm::Sha256,
            None,
            |_, _| {},
        )
        .unwrap_err();
        assert!(matches!(err, HashError::Io(_)));
    }

    #[test]
    fn algorithm_codes_roundtrip() {
        for algo in HashAlgorithm::ALL {
            assert_eq!(HashAlgorithm::from_code(algo.code()), algo);
        }
    }

    #[test]
    fn duration_formatting() {
        assert_eq!(format_duration(42), "42 ms");
        assert_eq!(format_duration(1500), "1.50 s");
        assert_eq!(format_duration(65_000), "1 分 5 秒");
    }
}
