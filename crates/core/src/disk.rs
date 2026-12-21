use crate::error::CoreError;
use std::fs::{File, OpenOptions};
use std::path::Path;
use std::sync::Arc;

/// Manages a single `.part` file for concurrent positional writes without a merge phase.
#[derive(Clone)]
pub struct SparsePartWriter {
    file: Arc<File>,
}

impl SparsePartWriter {
    /// Opens or creates the `.part` file. On Windows NTFS, marks it sparse when requested.
    pub fn open(path: &Path, total_size: Option<u64>, use_sparse: bool) -> Result<Self, CoreError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;

        if use_sparse {
            let _ = try_mark_sparse(&file);
        }

        // Only extend file length when creating/smaller than target size so we never shrink a partial file.
        if let Some(size) = total_size {
            if file.metadata()?.len() < size {
                file.set_len(size)?;
            }
        }

        Ok(Self {
            file: Arc::new(file),
        })
    }

    /// Writes `data` at exact byte `offset` using positional I/O (safe across threads).
    pub async fn write_at(&self, offset: u64, data: Vec<u8>) -> Result<(), CoreError> {
        let file = Arc::clone(&self.file);
        tokio::task::spawn_blocking(move || write_all_at(&file, offset, &data))
            .await
            .map_err(|e| CoreError::Internal(format!("disk write task panicked: {e}")))?
    }

    /// Flushes OS buffers to durable storage before marking a download paused or complete.
    pub async fn sync(&self) -> Result<(), CoreError> {
        let file = Arc::clone(&self.file);
        tokio::task::spawn_blocking(move || file.sync_data())
            .await
            .map_err(|e| CoreError::Internal(format!("disk sync task panicked: {e}")))??;
        Ok(())
    }

    /// Truncates the file to `0` bytes (used when server invalidates resume via `200 OK`).
    pub async fn reset(&self, new_total_size: Option<u64>) -> Result<(), CoreError> {
        let file = Arc::clone(&self.file);
        tokio::task::spawn_blocking(move || {
            file.set_len(0)?;
            if let Some(size) = new_total_size {
                file.set_len(size)?;
            }
            Ok::<(), std::io::Error>(())
        })
        .await
        .map_err(|e| CoreError::Internal(format!("disk reset task panicked: {e}")))??;
        Ok(())
    }
}

#[cfg(windows)]
fn write_all_at(file: &File, mut offset: u64, mut buf: &[u8]) -> Result<(), CoreError> {
    use std::os::windows::fs::FileExt;
    while !buf.is_empty() {
        let written = file.seek_write(buf, offset)?;
        if written == 0 {
            return Err(CoreError::Io(std::io::Error::new(
                std::io::ErrorKind::WriteZero,
                "failed to write bytes to .part file",
            )));
        }
        offset += written as u64;
        buf = &buf[written..];
    }
    Ok(())
}

#[cfg(unix)]
fn write_all_at(file: &File, mut offset: u64, mut buf: &[u8]) -> Result<(), CoreError> {
    use std::os::unix::fs::FileExt;
    while !buf.is_empty() {
        let written = file.write_at(buf, offset)?;
        if written == 0 {
            return Err(CoreError::Io(std::io::Error::new(
                std::io::ErrorKind::WriteZero,
                "failed to write bytes to .part file",
            )));
        }
        offset += written as u64;
        buf = &buf[written..];
    }
    Ok(())
}

#[cfg(windows)]
fn try_mark_sparse(file: &File) -> std::io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::FSCTL_SET_SPARSE;

    let mut bytes_returned: u32 = 0;
    // SAFETY: Valid raw file handle; FSCTL_SET_SPARSE takes no input or output buffers.
    let ok = unsafe {
        DeviceIoControl(
            file.as_raw_handle() as _,
            FSCTL_SET_SPARSE,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            &mut bytes_returned,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn try_mark_sparse(_file: &File) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn writes_concurrent_non_overlapping_ranges_accurately() {
        let tmp = tempfile::TempDir::new().unwrap();
        let part = tmp.path().join("concurrent.part");
        let total = 4 * 64 * 1024u64;
        let writer = SparsePartWriter::open(&part, Some(total), true).unwrap();

        let mut handles = Vec::new();
        for i in 0..4u64 {
            let w = writer.clone();
            handles.push(tokio::spawn(async move {
                let data = vec![(i as u8) + 1; 64 * 1024];
                w.write_at(i * 64 * 1024, data).await.unwrap();
            }));
        }
        for h in handles {
            h.await.unwrap();
        }
        writer.sync().await.unwrap();

        let saved = std::fs::read(&part).unwrap();
        assert_eq!(saved.len() as u64, total);
        for i in 0..4usize {
            let slice = &saved[i * 64 * 1024..(i + 1) * 64 * 1024];
            assert!(slice.iter().all(|&b| b == (i as u8) + 1));
        }
    }
}
