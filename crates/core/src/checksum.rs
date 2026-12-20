use crate::error::CoreError;
use md5::Md5;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Read;
use std::path::Path;

const HASH_BUF_BYTES: usize = 1024 * 1024; // 1 MiB streaming buffer

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChecksumResult {
    pub algorithm: String,
    pub actual: String,
    pub expected: Option<String>,
    pub matched: Option<bool>,
}

/// Computes SHA-256 or MD5 digest of a file using streaming 1 MiB chunks.
pub fn compute_file_checksum(
    path: &Path,
    algorithm: &str,
    expected: Option<&str>,
) -> Result<ChecksumResult, CoreError> {
    let algo = algorithm.trim().to_ascii_lowercase();
    let mut file = File::open(path)?;
    let mut buf = vec![0u8; HASH_BUF_BYTES];

    let actual = match algo.as_str() {
        "sha256" | "sha-256" => {
            let mut hasher = Sha256::new();
            loop {
                let n = file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
            }
            to_hex(&hasher.finalize())
        }
        "md5" => {
            let mut hasher = Md5::new();
            loop {
                let n = file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
            }
            to_hex(&hasher.finalize())
        }
        _ => {
            return Err(CoreError::Internal(format!(
                "Unsupported hash algorithm '{algorithm}'; use sha256 or md5"
            )));
        }
    };

    let clean_expected = expected
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let matched = clean_expected.as_deref().map(|exp| exp == actual);

    Ok(ChecksumResult {
        algorithm: if algo == "md5" {
            "md5".to_string()
        } else {
            "sha256".to_string()
        },
        actual,
        expected: clean_expected,
        matched,
    })
}

/// Computes SHA-256 hex digest of a file (used by both the verifier and auto-updater).
pub fn sha256_file_hex(path: &Path) -> Result<String, CoreError> {
    Ok(compute_file_checksum(path, "sha256", None)?.actual)
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn computes_sha256_and_md5_accurately() {
        let mut tmp = tempfile::NamedTempFile::new().unwrap();
        tmp.write_all(b"downloadman").unwrap();
        tmp.flush().unwrap();

        let sha = compute_file_checksum(tmp.path(), "sha256", None).unwrap();
        assert_eq!(sha.actual.len(), 64);

        let verify_ok = compute_file_checksum(tmp.path(), "sha256", Some(&sha.actual)).unwrap();
        assert_eq!(verify_ok.matched, Some(true));

        let verify_bad = compute_file_checksum(tmp.path(), "sha256", Some("deadbeef")).unwrap();
        assert_eq!(verify_bad.matched, Some(false));

        let md5 = compute_file_checksum(tmp.path(), "md5", None).unwrap();
        assert_eq!(md5.actual.len(), 32);
    }
}
