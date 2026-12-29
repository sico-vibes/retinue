//! Model cache and download manager.
//!
//! Downloads pinned HuggingFace files with per-file SHA-256 verification and
//! resume support. Mirrors Orca's model-manager behavior (immutable revisions,
//! per-file hashes, resumable transport) without the Node runtime.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Minimum spacing between progress reports while streaming a file.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(150);

use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::error::{SpeechError, SpeechResult};
use crate::manifest::{SpeechDownloadFile, SpeechModelManifest};

/// Reduce a model id to a filesystem-safe folder name.
pub fn sanitize_model_id(model_id: &str) -> String {
    model_id
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' || character == '.' {
                character
            } else {
                '_'
            }
        })
        .collect()
}

pub fn model_directory(cache_root: &Path, model_id: &str) -> PathBuf {
    cache_root.join(sanitize_model_id(model_id))
}

/// Where a host with no desktop shell keeps speech models: Retinue's data folder
/// under the platform's own rule. The desktop shell passes its app data folder
/// instead (Tauri maps that to `$XDG_DATA_HOME` on Linux), so this is the
/// fallback for a caller that has none; both end up inside the user's data
/// folder on every platform.
pub fn default_cache_root() -> PathBuf {
    cache_root_from(|name| std::env::var_os(name), cfg!(windows), std::env::temp_dir())
}

/// The rule above, separated from the environment it reads so both platforms'
/// answers are tested wherever the tests run.
pub fn cache_root_from(lookup: impl Fn(&str) -> Option<OsString>, windows: bool, temp: PathBuf) -> PathBuf {
    let present = |name: &str| lookup(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    if windows {
        if let Some(local) = present("LOCALAPPDATA") {
            return local.join("Retinue").join("speech-models");
        }
    } else {
        if let Some(data) = present("XDG_DATA_HOME") {
            return data.join("retinue").join("speech-models");
        }
        if let Some(home) = present("HOME") {
            return home.join(".local").join("share").join("retinue").join("speech-models");
        }
    }
    temp.join("Retinue").join("speech-models")
}

/// `None` when the model's engine does not run here. A download is refused
/// before a byte is fetched, and the refusal names the model rather than a path.
pub fn unavailable_reason(manifest: &SpeechModelManifest) -> Option<String> {
    (!manifest.available_on_this_platform()).then(|| {
        format!("{} needs an engine that is published for Windows only, so it cannot be installed on this computer.", manifest.label)
    })
}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex(&hasher.finalize())
}

pub fn sha256_file_blocking(path: &Path) -> SpeechResult<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push_str(&format!("{byte:02x}"));
    }
    output
}

/// Fast presence check used on startup: size match only. Full hashing of a
/// multi-hundred-megabyte encoder on every launch is not worth it; the hash is
/// verified once, immediately after a download completes.
pub fn has_expected_size(path: &Path, file: &SpeechDownloadFile) -> bool {
    std::fs::metadata(path)
        .map(|metadata| metadata.len() == file.size_bytes)
        .unwrap_or(false)
}

/// True when every pinned file is present at its expected size.
pub fn model_is_ready(directory: &Path, manifest: &SpeechModelManifest) -> bool {
    manifest
        .download_files
        .iter()
        .all(|file| has_expected_size(&directory.join(&file.name), file))
}

/// Ensure the model is fully cached, downloading and verifying anything missing.
pub async fn ensure_model<F>(
    client: &reqwest::Client,
    cache_root: &Path,
    manifest: &SpeechModelManifest,
    mut progress: F,
) -> SpeechResult<PathBuf>
where
    F: FnMut(u64, u64) + Send,
{
    if let Some(reason) = unavailable_reason(manifest) {
        return Err(SpeechError::Unavailable(reason));
    }
    let directory = model_directory(cache_root, &manifest.id);
    tokio::fs::create_dir_all(&directory).await?;
    let total = manifest.size_bytes;
    let mut completed: u64 = 0;
    progress(completed, total);
    for file in &manifest.download_files {
        let destination = directory.join(&file.name);
        if has_expected_size(&destination, file) {
            completed += file.size_bytes;
            progress(completed, total);
            continue;
        }
        let base = completed;
        let mut last_emit: Option<Instant> = None;
        download_one(client, file, &destination, |written| {
            let now = Instant::now();
            let due = last_emit
                .map(|previous| now.duration_since(previous) >= PROGRESS_INTERVAL)
                .unwrap_or(true);
            if due {
                last_emit = Some(now);
                progress(base + written, total);
            }
        })
        .await?;
        completed = base + file.size_bytes;
        progress(completed, total);
    }
    Ok(directory)
}

async fn download_one<F>(
    client: &reqwest::Client,
    file: &SpeechDownloadFile,
    destination: &Path,
    mut on_bytes: F,
) -> SpeechResult<()>
where
    F: FnMut(u64) + Send,
{
    let partial = destination.with_file_name(format!("{}.partial", file.name));
    let mut existing = tokio::fs::metadata(&partial)
        .await
        .map(|metadata| metadata.len())
        .unwrap_or(0);
    // Nothing is left to continue of a part as long as the whole file, and a longer one is not
    // this file: both start again.
    if existing >= file.size_bytes {
        let _ = tokio::fs::remove_file(&partial).await;
        existing = 0;
    }

    let mut request = client.get(&file.url);
    if existing > 0 {
        request = request.header(reqwest::header::RANGE, format!("bytes={existing}-"));
    }
    // A server's error page is not part of the model. Written to the file, it spoiled the
    // next attempt too (25 December 2026).
    let mut response = request
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| SpeechError::Download(error.to_string()))?;

    let resume = existing > 0 && response.status() == reqwest::StatusCode::PARTIAL_CONTENT;
    let mut handle = if resume {
        tokio::fs::OpenOptions::new()
            .append(true)
            .open(&partial)
            .await?
    } else {
        tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&partial)
            .await?
    };

    let mut written: u64 = if resume { existing } else { 0 };
    on_bytes(written);
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| SpeechError::Download(error.to_string()))?
    {
        handle.write_all(&chunk).await?;
        written += chunk.len() as u64;
        on_bytes(written);
    }
    handle.flush().await?;
    drop(handle);

    let metadata = tokio::fs::metadata(&partial).await?;
    if metadata.len() != file.size_bytes {
        return Err(SpeechError::Integrity(format!(
            "{}: expected {} bytes, found {}",
            file.name,
            file.size_bytes,
            metadata.len()
        )));
    }
    let actual = sha256_file_blocking(&partial)?;
    if !actual.eq_ignore_ascii_case(&file.sha256) {
        let _ = tokio::fs::remove_file(&partial).await;
        return Err(SpeechError::Integrity(file.name.clone()));
    }
    tokio::fs::rename(&partial, destination).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{has_expected_size, model_directory, sanitize_model_id, sha256_bytes, sha256_file_blocking};
    use crate::manifest::SpeechDownloadFile;
    use std::path::Path;

    #[test]
    fn model_ids_are_filesystem_safe() {
        assert_eq!(sanitize_model_id("parakeet-tdt-0.6b-v3-int8"), "parakeet-tdt-0.6b-v3-int8");
        assert_eq!(sanitize_model_id("a/b c"), "a_b_c");
    }

    #[test]
    fn model_directory_joins_sanitized_id() {
        let directory = model_directory(Path::new("C:/cache"), "a/b");
        assert!(directory.ends_with("a_b"));
    }

    #[test]
    fn sha256_matches_known_vector() {
        assert_eq!(
            sha256_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn file_hash_matches_byte_hash() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("tokens.txt");
        std::fs::write(&path, b"abc").unwrap();
        assert_eq!(sha256_file_blocking(&path).unwrap(), sha256_bytes(b"abc"));
    }

    #[test]
    fn size_check_rejects_mismatch() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("decoder.onnx");
        std::fs::write(&path, b"1234").unwrap();
        let file = SpeechDownloadFile {
            name: "decoder.onnx".into(),
            url: "https://example.invalid".into(),
            size_bytes: 4,
            sha256: sha256_bytes(b"1234"),
        };
        assert!(has_expected_size(&path, &file));
        let wrong = SpeechDownloadFile {
            size_bytes: 5,
            ..file
        };
        assert!(!has_expected_size(&path, &wrong));
    }

    /// Answers each connection with the next of `answers`, and returns what was asked.
    async fn serve(answers: Vec<&'static str>) -> (String, tokio::task::JoinHandle<Vec<String>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/model", listener.local_addr().unwrap());
        let asked = tokio::spawn(async move {
            let mut asked = Vec::new();
            for answer in answers {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                let mut chunk = [0u8; 1024];
                while !request.windows(4).any(|end| end == b"\r\n\r\n") {
                    let read = stream.read(&mut chunk).await.unwrap();
                    if read == 0 { break; }
                    request.extend_from_slice(&chunk[..read]);
                }
                asked.push(String::from_utf8_lossy(&request).to_lowercase());
                stream.write_all(answer.as_bytes()).await.unwrap();
            }
            asked
        });
        (url, asked)
    }

    /// 25 December 2026: the page of a busy server was kept as the start of the model, so
    /// the next attempt failed as well.
    #[tokio::test]
    async fn a_refused_download_does_not_spoil_the_next_one() {
        let (url, asked) = serve(vec![
            "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 4\r\nConnection: close\r\n\r\nbusy",
            "HTTP/1.1 200 OK\r\nContent-Length: 9\r\nConnection: close\r\n\r\nthe model",
            "HTTP/1.1 206 Partial Content\r\nContent-Length: 5\r\nConnection: close\r\n\r\nmodel",
            "HTTP/1.1 200 OK\r\nContent-Length: 9\r\nConnection: close\r\n\r\nthe model",
        ]).await;
        let directory = tempfile::tempdir().unwrap();
        let destination = directory.path().join("model.onnx");
        let partial = directory.path().join("model.onnx.partial");
        let file = SpeechDownloadFile { name: "model.onnx".into(), url, size_bytes: 9, sha256: sha256_bytes(b"the model") };
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let limit = std::time::Duration::from_secs(10);
        let download = || tokio::time::timeout(limit, super::download_one(&client, &file, &destination, |_| {}));
        assert!(download().await.unwrap().unwrap_err().to_string().contains("503"));
        assert!(!partial.exists(), "nothing of the error page is kept");
        download().await.unwrap().unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"the model");
        // Half a file is still continued, and one that is too long is started again.
        std::fs::write(&partial, b"the ").unwrap();
        download().await.unwrap().unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"the model");
        std::fs::write(&partial, b"something longer").unwrap();
        download().await.unwrap().unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"the model");
        let asked = tokio::time::timeout(limit, asked).await.unwrap().unwrap();
        let ranges: Vec<_> = asked.iter().map(|request| request.lines().find(|line| line.starts_with("range:"))).collect();
        assert_eq!(ranges, [None, None, Some("range: bytes=4-"), None]);
    }

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<std::ffi::OsString> {
        let map: std::collections::HashMap<String, std::ffi::OsString> =
            pairs.iter().map(|(key, value)| ((*key).to_owned(), std::ffi::OsString::from(value))).collect();
        move |name| map.get(name).cloned()
    }

    #[test]
    fn the_default_cache_root_follows_each_platforms_own_rule() {
        use super::cache_root_from;
        let temp = Path::new("C:/tmp").to_path_buf();
        assert_eq!(
            cache_root_from(env(&[("LOCALAPPDATA", "C:/Users/u/AppData/Local")]), true, temp.clone()),
            Path::new("C:/Users/u/AppData/Local").join("Retinue").join("speech-models")
        );
        assert_eq!(
            cache_root_from(env(&[("XDG_DATA_HOME", "/home/u/.local/share")]), false, temp.clone()),
            Path::new("/home/u/.local/share").join("retinue").join("speech-models")
        );
        assert_eq!(
            cache_root_from(env(&[("HOME", "/home/u")]), false, temp.clone()),
            Path::new("/home/u/.local/share/retinue/speech-models"),
            "a host with no XDG_DATA_HOME uses ~/.local/share"
        );
        assert_eq!(
            cache_root_from(env(&[("LOCALAPPDATA", "C:/Users/u/AppData/Local")]), false, temp.clone()),
            temp.join("Retinue").join("speech-models"),
            "a Unix host does not read the Windows variable"
        );
        assert_eq!(cache_root_from(env(&[]), true, temp.clone()), temp.join("Retinue").join("speech-models"));
    }

    #[tokio::test]
    async fn a_model_whose_engine_runs_elsewhere_is_refused_before_a_download() {
        use super::ensure_model;
        let whistle = crate::catalog::get_catalog_model(crate::catalog::WHISTLE_MODEL_ID).unwrap();
        if whistle.available_on_this_platform() {
            // Windows is where the pinned Needle engine runs; the download itself
            // is a network call, and no unit test may make one.
            return;
        }
        let client = reqwest::Client::builder().build().unwrap();
        let directory = tempfile::tempdir().unwrap();
        let error = ensure_model(&client, directory.path(), whistle, |_, _| {}).await.unwrap_err();
        assert!(matches!(error, crate::error::SpeechError::Unavailable(_)), "{error}");
        assert!(error.to_string().contains("Windows only"), "{error}");
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0, "nothing was created");
    }
}
