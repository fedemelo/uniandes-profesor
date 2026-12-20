//! Extraction of untrusted zips, bounded in entries, paths and total bytes.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Component, Path};

use thiserror::Error;
use zip::ZipArchive;

pub const MAX_TOTAL_BYTES: u64 = 100 * 1024 * 1024;
const CHUNK_SIZE: usize = 64 * 1024;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub entries: usize,
    pub total_bytes: u64,
    /// Cheap check on what the zip claims; `total_bytes` is the real backstop.
    pub compression_ratio: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self { entries: 2000, total_bytes: MAX_TOTAL_BYTES, compression_ratio: 100 }
    }
}

#[derive(Debug, Error)]
pub enum ExtractError {
    /// The archive itself is unsafe or corrupt.
    #[error("{0}")]
    Rejected(String),
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Extracts a zip and returns how many bytes it wrote, so a caller unpacking several can cap their
/// total. Bytes are counted from the decompressed stream, since a zip can misstate its own sizes.
pub fn extract(zip_path: &Path, target: &Path, limits: &Limits) -> Result<u64, ExtractError> {
    let shown_name = zip_path.file_name().unwrap_or_default().to_string_lossy();
    let reject = |reason: String| ExtractError::Rejected(format!("{shown_name}: {reason}"));
    let corrupt = |error: &dyn std::fmt::Display| reject(format!("corrupt zip: {error}"));

    let mut archive = ZipArchive::new(File::open(zip_path)?).map_err(|e| corrupt(&e))?;
    if archive.len() > limits.entries {
        let count = archive.len();
        return Err(reject(format!("{count} entries exceeds limit of {}", limits.entries)));
    }
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index).map_err(|e| corrupt(&e))?;
        if entry.size() > entry.compressed_size().saturating_mul(limits.compression_ratio)
            && entry.compressed_size() > 0
        {
            return Err(reject(format!(
                "{} claims a compression ratio over the limit of {}x",
                entry.name(),
                limits.compression_ratio
            )));
        }
    }

    let mut total = 0;
    let mut chunk = vec![0; CHUNK_SIZE];
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|e| corrupt(&e))?;
        if entry.is_dir() {
            continue;
        }
        let relative = Path::new(entry.name());
        let is_safe = |part| matches!(part, Component::Normal(_) | Component::CurDir);
        if !relative.components().all(is_safe) {
            return Err(reject(format!("unsafe path {}", entry.name())));
        }
        let destination = target.join(relative);
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = File::create(destination)?;
        loop {
            let read = match entry.read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => return Err(corrupt(&error)),
            };
            total += read as u64;
            if total > limits.total_bytes {
                return Err(reject(format!("extraction exceeds {} bytes", limits.total_bytes)));
            }
            file.write_all(&chunk[..read])?;
        }
    }
    Ok(total)
}

#[cfg(test)]
pub mod test_support {
    use super::*;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    pub fn write_zip(path: &Path, method: CompressionMethod, files: &[(&str, &[u8])]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut zip = ZipWriter::new(File::create(path).unwrap());
        for (name, content) in files {
            let options = SimpleFileOptions::default().compression_method(method);
            zip.start_file(*name, options).unwrap();
            zip.write_all(content).unwrap();
        }
        zip.finish().unwrap();
    }
}

#[cfg(test)]
mod tests {
    use zip::CompressionMethod::{Deflated, Stored};

    use super::test_support::write_zip;
    use super::*;

    fn extract_files(
        method: zip::CompressionMethod,
        files: &[(&str, &[u8])],
        limits: &Limits,
    ) -> (tempfile::TempDir, Result<u64, ExtractError>) {
        let tmp = tempfile::tempdir().unwrap();
        let zip_path = tmp.path().join("test.zip");
        write_zip(&zip_path, method, files);
        let result = extract(&zip_path, &tmp.path().join("out"), limits);
        (tmp, result)
    }

    fn assert_rejected(method: zip::CompressionMethod, files: &[(&str, &[u8])], limits: &Limits) {
        let (_tmp, result) = extract_files(method, files, limits);
        assert!(matches!(result, Err(ExtractError::Rejected(_))), "{result:?}");
    }

    #[test]
    fn extracts_a_normal_zip() {
        let files: [(&str, &[u8]); 2] = [("a.txt", b"hello"), ("sub/b.txt", b"world")];

        let (tmp, result) = extract_files(Deflated, &files, &Limits::default());

        assert_eq!(result.unwrap(), 10);
        assert_eq!(fs::read(tmp.path().join("out/a.txt")).unwrap(), b"hello");
        assert_eq!(fs::read(tmp.path().join("out/sub/b.txt")).unwrap(), b"world");
    }

    #[test]
    fn rejects_path_traversal() {
        assert_rejected(Deflated, &[("../escape.txt", b"pwned")], &Limits::default());
    }

    #[test]
    fn rejects_absolute_path() {
        assert_rejected(Deflated, &[("/etc/passwd", b"pwned")], &Limits::default());
    }

    #[test]
    fn rejects_high_compression_ratio() {
        let zeros = vec![0; 5_000_000];
        assert_rejected(Deflated, &[("bomb.bin", &zeros)], &Limits::default());
    }

    #[test]
    fn rejects_over_byte_cap_even_with_honest_metadata() {
        let limits = Limits { total_bytes: 100_000, ..Limits::default() };
        assert_rejected(Stored, &[("large.bin", &vec![7; 200_000])], &limits);
    }

    #[test]
    fn rejects_too_many_entries() {
        let limits = Limits { entries: 2, ..Limits::default() };
        assert_rejected(Deflated, &[("a", b"x"), ("b", b"x"), ("c", b"x")], &limits);
    }

    #[test]
    fn rejects_a_file_that_is_not_a_zip() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("fake.zip");
        fs::write(&path, b"not a zip").unwrap();

        let result = extract(&path, tmp.path(), &Limits::default());

        assert!(matches!(result, Err(ExtractError::Rejected(_))));
    }
}
