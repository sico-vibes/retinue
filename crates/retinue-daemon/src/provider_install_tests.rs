//! Installing and updating the coding-agent CLIs (21 November 2026).
//!
//! Everything here runs against a local stub origin (`agent_install::TEST_ORIGIN`,
//! the `GH_STUB`/`TEST_ROOTS` pattern this repository already uses): the publisher
//! addresses are replaced by a loopback server this file starts, so **no test
//! touches the network** and none downloads a real build. What the suite proves is
//! the module's rules, not a publisher's current release: a good install, a wrong
//! digest, a truncated download, an entry that escapes, a symlink, a damaged
//! receipt, an in-use previous version, a cancel, a refusal for a paired device,
//! and the per-provider table.

use crate::agent_install::{self, Kind};
use crate::remote::policy::{self, MethodClass};
use crate::AppState;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The stub origin is one process-wide seam, so the tests that use it take turns
/// (the `import_tests` lesson).
static ORIGIN_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn lock() -> tokio::sync::MutexGuard<'static, ()> {
    ORIGIN_LOCK.lock().await
}

/// Points the module at the stub for as long as it lives.
struct Origin;

impl Origin {
    fn set(origin: &str) -> Origin {
        *agent_install::TEST_ORIGIN.lock().unwrap() = Some(origin.to_owned());
        Origin
    }
}

impl Drop for Origin {
    fn drop(&mut self) {
        *agent_install::TEST_LIMIT.lock().unwrap() = None;
        *agent_install::TEST_ORIGIN.lock().unwrap() = None;
    }
}

// ---------------------------------------------------------------------------
// The stub origin

#[derive(Clone)]
struct Reply {
    status: u16,
    body: Vec<u8>,
    /// Write only this many bytes of the body, then close: a truncated download.
    send: Option<usize>,
    /// Wait this long before answering, so a cancel has somewhere to land.
    delay: Option<Duration>,
    /// Write the body in this many pieces, with this long between two of them.
    pieces: Option<(usize, Duration)>,
}

impl Reply {
    fn ok(body: Vec<u8>) -> Reply {
        Reply { status: 200, body, send: None, delay: None, pieces: None }
    }
    fn text(body: &str) -> Reply {
        Reply::ok(body.as_bytes().to_vec())
    }
    fn truncated(body: Vec<u8>, send: usize) -> Reply {
        Reply { status: 200, body, send: Some(send), delay: None, pieces: None }
    }
    fn slow(body: Vec<u8>) -> Reply {
        Reply { status: 200, body, send: None, delay: Some(Duration::from_millis(800)), pieces: None }
    }
    fn paced(body: Vec<u8>, pieces: usize, gap: Duration) -> Reply {
        Reply { status: 200, body, send: None, delay: None, pieces: Some((pieces, gap)) }
    }
    fn missing() -> Reply {
        Reply { status: 404, body: b"not found".to_vec(), send: None, delay: None, pieces: None }
    }
}

/// Binds a port and answers the routes the builder makes for it. Bind first, then
/// build the routes, so a publisher document can name this stub's own address.
async fn serve_with(build: impl FnOnce(&str) -> Vec<(String, Reply)>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let origin = format!("http://127.0.0.1:{port}");
    let routes: Arc<HashMap<String, Reply>> = Arc::new(build(&origin).into_iter().collect());
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else { break };
            let routes = routes.clone();
            tokio::spawn(async move {
                use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
                let mut head = String::new();
                let mut buffer = [0u8; 4096];
                while !head.contains("\r\n\r\n") {
                    match socket.read(&mut buffer).await {
                        Ok(0) | Err(_) => return,
                        Ok(read) => head.push_str(&String::from_utf8_lossy(&buffer[..read])),
                    }
                }
                let path = head.split_whitespace().nth(1).unwrap_or("/").to_owned();
                let reply = routes.get(&path).cloned().unwrap_or_else(Reply::missing);
                if let Some(delay) = reply.delay {
                    tokio::time::sleep(delay).await;
                }
                let head = format!("HTTP/1.1 {} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", reply.status, reply.body.len());
                let _ = socket.write_all(head.as_bytes()).await;
                let body = match reply.send {
                    Some(send) => &reply.body[..send.min(reply.body.len())],
                    None => &reply.body[..],
                };
                let (pieces, gap) = reply.pieces.unwrap_or((1, Duration::ZERO));
                for (index, piece) in body.chunks(body.len().div_ceil(pieces).max(1)).enumerate() {
                    if index > 0 {
                        tokio::time::sleep(gap).await;
                    }
                    let _ = socket.write_all(piece).await;
                    let _ = socket.flush().await;
                }
            });
        }
    });
    format!("http://127.0.0.1:{port}")
}

fn temp(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("retinue-install-{tag}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        writer.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

/// One tar entry per tuple with the given typeflag, gzip'd. A stub archive: the
/// module reads the name, the size and the type, and refuses a link.
fn tar_gz(entries: &[(&str, u8, &[u8])]) -> Vec<u8> {
    let mut tar = Vec::new();
    for (name, typeflag, bytes) in entries {
        let mut header = [0u8; 512];
        let name_bytes = name.as_bytes();
        header[..name_bytes.len().min(100)].copy_from_slice(&name_bytes[..name_bytes.len().min(100)]);
        header[100..107].copy_from_slice(b"0000755");
        header[108..115].copy_from_slice(b"0000000");
        header[116..123].copy_from_slice(b"0000000");
        header[124..135].copy_from_slice(format!("{:011o}", bytes.len()).as_bytes());
        header[136..147].copy_from_slice(b"00000000000");
        header[156] = *typeflag;
        header[257..262].copy_from_slice(b"ustar");
        header[263..265].copy_from_slice(b"00");
        tar.extend_from_slice(&header);
        tar.extend_from_slice(bytes);
        tar.extend(std::iter::repeat_n(0u8, (512 - bytes.len() % 512) % 512));
    }
    tar.extend(std::iter::repeat_n(0u8, 1024));
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(&tar).unwrap();
    encoder.finish().unwrap()
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    agent_install::hex_encode(&sha2::Sha256::digest(bytes))
}

fn sha512_integrity(bytes: &[u8]) -> String {
    use base64::Engine as _;
    use sha2::Digest as _;
    format!("sha512-{}", base64::engine::general_purpose::STANDARD.encode(sha2::Sha512::digest(bytes)))
}

/// A state whose data folder is a temp folder, so `agents/<provider>` lands there.
fn state_with_data(tag: &str) -> (AppState, tokio::sync::broadcast::Receiver<retinue_protocol::EventEnvelope>, PathBuf) {
    let (st, rx) = crate::phase2a_tests::state();
    let data = temp(tag);
    *st.team.data_dir.lock().unwrap() = Some(data.clone());
    (st, rx, data)
}

/// The Codex routes: a GitHub release with a bare `.exe` asset and its
/// `codex-package_SHA256SUMS`. Codex is the one managed provider left that uses
/// the GitHub release path, so the pipeline's own tests drive it.
fn codex_routes(origin: &str, asset: &[u8], checksum: &str) -> Vec<(String, Reply)> {
    let name = "codex-x86_64-pc-windows-msvc.exe";
    let release = json!({
        "tag_name": "rust-v1.6.0",
        "assets": [
            { "name": name, "size": asset.len(), "browser_download_url": format!("{origin}/asset/codex.exe") },
            { "name": "codex-package_SHA256SUMS", "size": 80, "browser_download_url": format!("{origin}/asset/SHA256SUMS") },
        ]
    });
    vec![
        ("/repos/openai/codex/releases/latest".to_owned(), Reply::text(&release.to_string())),
        ("/asset/codex.exe".to_owned(), Reply::ok(asset.to_vec())),
        ("/asset/SHA256SUMS".to_owned(), Reply::text(&format!("{checksum}  {name}\n"))),
    ]
}

async fn wait_for_job(st: &AppState, job: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(row) = st.agent_install.with(job, |row| row.value()) {
            if matches!(row["phase"].as_str(), Some("done" | "failed" | "cancelled")) {
                return row;
            }
        }
        assert!(Instant::now() < deadline, "the install did not finish: {job}");
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
}

/// Starts a managed-mode Codex install against the stub and answers the job's end.
async fn run_codex_install(tag: &str, asset: Vec<u8>, checksum: String, slow: bool) -> (String, PathBuf, Vec<String>) {
    let (st, mut rx, data) = state_with_data(tag);
    let origin = serve_with(|origin| {
        let mut routes = codex_routes(origin, &asset, &checksum);
        if slow {
            routes[1].1 = Reply::slow(asset.clone());
        }
        routes
    })
    .await;
    let _guard = Origin::set(&origin);
    st.db.set_setting(&agent_install::mode_key("codex"), &json!("manage")).unwrap();
    let plan = agent_install::plan_reply(&st, "codex").await.unwrap()["plan"].clone();
    let started = agent_install::rpc(&st, "runtime.install", &json!({
        "provider": "codex", "confirm": true, "version": plan["version"], "digestPrefix": plan["digestPrefix"],
    })).await.unwrap();
    let finished = wait_for_job(&st, started["jobId"].as_str().unwrap()).await;
    let mut phases = Vec::new();
    while let Ok(event) = rx.try_recv() {
        if event.event_type == agent_install::EVENT {
            phases.push(event.payload["phase"].as_str().unwrap_or("").to_owned());
        }
    }
    (finished["error"].as_str().unwrap_or("").to_owned(), data, phases)
}

// ---------------------------------------------------------------------------
// The per-provider table

#[test]
fn the_provider_table_is_what_the_design_says() {
    // A golden: a provider added without a source, or a page that moved, is a
    // deliberate change to this line, not a silent one.
    let golden: [(&str, &str, &str, bool, &str); 5] = [
        ("claude", "Claude Code", "claude", true, "https://docs.claude.com/en/docs/claude-code/setup"),
        ("codex", "Codex", "codex", true, "https://github.com/openai/codex"),
        ("opencode", "OpenCode", "opencode", true, "https://github.com/sst/opencode"),
        ("grok", "Grok Build", "grok", false, "https://x.ai/cli"),
        ("antigravity", "Antigravity", "agy", false, "https://antigravity.google/docs/getting-started"),
    ];
    assert_eq!(agent_install::ROWS.len(), golden.len());
    for (row, (provider, display, command, one_click, page)) in agent_install::ROWS.iter().zip(golden) {
        assert_eq!(row.provider, provider);
        assert_eq!(row.display_name, display);
        assert_eq!(row.command, command);
        assert_eq!(row.source.is_some(), one_click, "{provider}");
        assert_eq!(row.page, page, "{provider}");
        if one_click {
            assert!(!row.entries.is_empty(), "{provider} needs an entry name an archive can match");
        }
    }
    // Every provider Retinue discovers has a row, and no row invents one.
    for provider in retinue_runtime::discovery_ids() {
        assert!(agent_install::ROWS.iter().any(|row| row.provider == provider), "{provider} has no install row");
    }
    // The three managed providers download from the hosts Retinue allows.
    let sources: Vec<(&str, &str)> = agent_install::ROWS
        .iter()
        .filter_map(|row| row.source.map(|source| (row.provider, match source {
            agent_install::Source::ClaudeManifest => "downloads.claude.ai",
            agent_install::Source::GitHubAsset { .. } => "api.github.com",
            agent_install::Source::NpmPlatform { .. } => "registry.npmjs.org",
        })))
        .collect();
    assert_eq!(sources, vec![("claude", "downloads.claude.ai"), ("codex", "api.github.com"), ("opencode", "registry.npmjs.org")]);
}

#[tokio::test]
async fn a_provider_without_a_digest_story_answers_a_link_and_nothing_else() {
    let _lock = lock().await;
    let (st, _rx, data) = state_with_data("link");
    // Grok Build answers a link only where no `grok` is installed: an installed
    // copy is updated by its own `grok update` (see the adopt tests below).
    let grok_installed = retinue_runtime::find_on_path("grok").is_some();
    for provider in ["grok", "antigravity"] {
        if provider == "grok" && grok_installed {
            continue;
        }
        let reply = agent_install::plan_reply(&st, provider).await.unwrap();
        let plan = &reply["plan"];
        assert_eq!(plan["mode"], "link", "{provider}");
        assert_eq!(plan["supported"], false, "{provider}");
        assert_eq!(plan["version"], Value::Null, "{provider}");
        assert!(plan["page"].as_str().is_some_and(|page| page.starts_with("https://")), "{provider}");
        assert!(!data.join("agents").exists(), "{provider} wrote nothing");
    }
    // An install of a link-only provider is refused with its own sentence.
    let refused = agent_install::rpc(&st, "runtime.install", &json!({"provider": "antigravity", "confirm": true})).await.unwrap_err();
    assert_eq!(refused.0, axum::http::StatusCode::CONFLICT);
    assert!(refused.1.message.contains("Open its install page"), "{}", refused.1.message);
    let _ = std::fs::remove_dir_all(&data);
}

// ---------------------------------------------------------------------------
// Manage: the good path

#[tokio::test]
async fn a_managed_install_downloads_checks_and_publishes_a_receipt() {
    let _lock = lock().await;
    let (st, mut rx, data) = state_with_data("good");
    let asset = b"MZ the stub coding agent".to_vec();
    let checksum = sha256_hex(&asset);
    let origin = serve_with(|origin| codex_routes(origin, &asset, &checksum)).await;
    let _origin = Origin::set(&origin);
    st.db.set_setting(&agent_install::mode_key("codex"), &json!("manage")).unwrap();

    let plan = agent_install::plan_reply(&st, "codex").await.unwrap()["plan"].clone();
    assert_eq!(plan["mode"], "manage");
    assert_eq!(plan["version"], "1.6.0");
    assert_eq!(plan["sourceHost"], "api.github.com");
    assert_eq!(plan["digestPrefix"], &checksum[..12]);
    assert_eq!(plan["digestAlgorithm"], "sha256");
    assert_eq!(plan["bytes"], asset.len());
    assert!(plan["freeBytes"].as_u64().is_some() || cfg!(not(windows)), "a plan states the free space where the platform answers it");
    assert_eq!(plan["runsTurn"], false);
    assert_eq!(plan["autoUpdate"], false);

    let started = agent_install::rpc(&st, "runtime.install", &json!({
        "provider": "codex", "confirm": true, "version": plan["version"], "digestPrefix": plan["digestPrefix"],
    })).await.unwrap();
    let job = started["jobId"].as_str().unwrap().to_owned();
    let finished = wait_for_job(&st, &job).await;
    assert_eq!(finished["phase"], "done", "{finished}");
    assert_eq!(finished["version"], "1.6.0");

    // The version folder, the receipt, and discovery's own answer.
    let folder = data.join("agents").join("codex");
    let installed = folder.join("1.6.0").join("codex-x86_64-pc-windows-msvc.exe");
    assert_eq!(std::fs::read(&installed).unwrap(), asset);
    let entry = retinue_runtime::managed_entry(&data.join("agents"), "codex").expect("the receipt names the installed copy");
    assert_eq!(entry.version, "1.6.0");
    assert_eq!(entry.digest, checksum);
    assert_eq!(entry.command.executable, installed);
    // No staging is left behind.
    let staging = folder.join("staging");
    assert!(!staging.exists() || std::fs::read_dir(&staging).unwrap().next().is_none());

    // The consent record names the version and the digest, and no client may set it.
    let settings = st.db.settings().unwrap();
    let consent_key = agent_install::consent_key("codex");
    let auto_key = agent_install::auto_update_key("codex");
    let consent = &settings[&consent_key];
    assert_eq!(consent["version"], "1.6.0");
    assert_eq!(consent["digest"], checksum);
    assert_eq!(consent["sourceHost"], "api.github.com");
    assert!(consent["at"].as_str().is_some_and(|at| at.contains('T')));
    assert_eq!(settings[&auto_key], Value::Null, "auto-update is off by default");
    assert_eq!(crate::validate_setting(&consent_key, &json!({})).unwrap_err().1.code, "invalid_argument");

    // The event carries provider, phase, version, bytes and the installer's
    // latest line, and nothing else.
    let mut phases = Vec::new();
    while let Ok(event) = rx.try_recv() {
        if event.event_type != agent_install::EVENT {
            continue;
        }
        let mut keys: Vec<String> = event.payload.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(
            keys,
            ["bytesDone", "bytesPerSecond", "bytesTotal", "lastActivityAt", "line", "log", "percent", "phase", "phaseStartedAt", "provider", "stalled", "startedAt", "version"],
            "{}",
            event.payload
        );
        let text = event.payload.to_string();
        assert!(!text.contains("http"), "an event never names a URL: {text}");
        assert!(!text.contains(&data.display().to_string()), "an event never names a path: {text}");
        phases.push(event.payload["phase"].as_str().unwrap_or("").to_owned());
    }
    for phase in ["downloading", "checking", "installing", "done"] {
        assert!(phases.iter().any(|seen| seen == phase), "{phase} was not announced: {phases:?}");
    }
    let _ = std::fs::remove_dir_all(&data);
}

// ---------------------------------------------------------------------------
// Manage: every refusal

#[tokio::test]
async fn a_wrong_digest_installs_nothing() {
    let _lock = lock().await;
    let zip = zip_bytes(&[("codex.exe", b"MZ a build nobody published")]);
    let (message, data, _) = run_codex_install("digest", zip, sha256_hex(b"something else"), false).await;
    assert_eq!(message, "The download did not match the publisher's checksum. Nothing was installed.");
    assert!(!data.join("agents").join("codex").join("1.6.0").exists());
    assert!(!data.join("agents").join("codex").join("current.json").exists());
    let _ = std::fs::remove_dir_all(&data);
}

/// One managed Codex install whose download arrives in `pieces`, with each request
/// limited to `limit`; answers the job's end.
async fn run_paced_install(tag: &str, pieces: usize, gap: Duration, limit: Duration) -> (Value, PathBuf) {
    let asset = b"MZ the stub coding agent, one piece at a time".to_vec();
    let checksum = sha256_hex(&asset);
    let (st, _rx, data) = state_with_data(tag);
    let origin = serve_with(|origin| {
        let mut routes = codex_routes(origin, &asset, &checksum);
        routes[1].1 = Reply::paced(asset.clone(), pieces, gap);
        routes
    })
    .await;
    let _origin = Origin::set(&origin);
    st.db.set_setting(&agent_install::mode_key("codex"), &json!("manage")).unwrap();
    let plan = agent_install::plan_reply(&st, "codex").await.unwrap()["plan"].clone();
    *agent_install::TEST_LIMIT.lock().unwrap() = Some(limit);
    let started = agent_install::rpc(&st, "runtime.install", &json!({
        "provider": "codex", "confirm": true, "version": plan["version"], "digestPrefix": plan["digestPrefix"],
    })).await.unwrap();
    (wait_for_job(&st, started["jobId"].as_str().unwrap()).await, data)
}

/// 24 December 2026: the whole download had to finish in 120 seconds, so an
/// ordinary connection could never install Claude Code. A download that keeps
/// arriving is left alone; the job's own 30 minutes is its limit.
#[tokio::test]
async fn a_slow_download_that_keeps_arriving_installs() {
    let _lock = lock().await;
    let (finished, data) = run_paced_install("paced", 8, Duration::from_millis(300), Duration::from_millis(1_500)).await;
    assert_eq!(finished["phase"], "done", "{finished}");
    let _ = std::fs::remove_dir_all(&data);
}

#[tokio::test]
async fn a_download_that_stops_arriving_still_ends() {
    let _lock = lock().await;
    let (finished, data) = run_paced_install("stalled", 2, Duration::from_secs(60), Duration::from_millis(500)).await;
    assert_eq!(finished["phase"], "failed", "{finished}");
    assert_eq!(finished["error"], "The download stopped before it finished. Nothing was installed.");
    assert!(!data.join("agents").join("codex").join("1.6.0").exists());
    let _ = std::fs::remove_dir_all(&data);
}

#[tokio::test]
async fn a_truncated_download_installs_nothing() {
    let _lock = lock().await;
    let zip = zip_bytes(&[("codex.exe", b"MZ the whole build")]);
    let checksum = sha256_hex(&zip);
    let (st, _rx, data) = state_with_data("truncated");
    let origin = serve_with(|origin| {
        let mut routes = codex_routes(origin, &zip, &checksum);
        routes[1].1 = Reply::truncated(zip.clone(), zip.len() / 2);
        routes
    })
    .await;
    let _origin = Origin::set(&origin);
    st.db.set_setting(&agent_install::mode_key("codex"), &json!("manage")).unwrap();
    let plan = agent_install::plan_reply(&st, "codex").await.unwrap()["plan"].clone();
    let started = agent_install::rpc(&st, "runtime.install", &json!({
        "provider": "codex", "confirm": true, "version": plan["version"], "digestPrefix": plan["digestPrefix"],
    })).await.unwrap();
    let finished = wait_for_job(&st, started["jobId"].as_str().unwrap()).await;
    assert_eq!(finished["phase"], "failed");
    let message = finished["error"].as_str().unwrap_or("");
    assert!(message.contains("stopped before it finished") || message.contains("different size"), "{message}");
    assert!(!data.join("agents").join("codex").join("1.6.0").exists());
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn an_archive_entry_that_escapes_is_refused() {
    // Codex's own asset is a bare file, so the archive rule is proven directly
    // on the unpacker: a name that leaves the folder is refused before anything
    // is written.
    for (tag, name) in [("dotdot", "../escaped.exe"), ("absolute", "/escaped.exe")] {
        let root = temp(&format!("escape-{tag}"));
        let archive = root.join("a.zip");
        std::fs::write(&archive, zip_bytes(&[(name, b"MZ out of bounds")])).unwrap();
        let into = root.join("out");
        std::fs::create_dir_all(&into).unwrap();
        let refused = agent_install::extract(&archive, Kind::Zip, &into, &["codex.exe"], None).unwrap_err();
        assert_eq!(refused, "The archive holds a folder that leaves the install folder. Nothing was installed.", "{tag}");
        assert!(!root.join("escaped.exe").exists(), "{tag}");
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn a_symlink_entry_is_refused() {
    let root = temp("symlink");
    let archive = root.join("codex.tgz");
    std::fs::write(&archive, tar_gz(&[("package/bin/codex", b'2', b"/etc/passwd")])).unwrap();
    {
        use std::io::Read as _;
        let mut raw = Vec::new();
        flate2::read::GzDecoder::new(std::fs::File::open(&archive).unwrap()).read_to_end(&mut raw).unwrap();
        // A symbolic link is the ASCII character '2', not the byte 2 (22 November 2026).
        assert_eq!(raw[156], b'2', "the fixture writes the typeflag at 156");
    }
    let into = root.join("out");
    std::fs::create_dir_all(&into).unwrap();
    let refused = agent_install::extract(&archive, Kind::TarGz, &into, &["codex"], None).unwrap_err();
    assert!(refused.contains("link"), "{refused}");
    assert!(!into.join("package").join("bin").join("codex").exists(), "nothing from the link is written");
    // A containing `..` in a tar entry is refused the same way the zip one is.
    std::fs::write(&archive, tar_gz(&[("../escaped", 0u8, b"MZ")])).unwrap();
    let refused = agent_install::extract(&archive, Kind::TarGz, &into, &["escaped"], None).unwrap_err();
    assert!(refused.contains("leaves the install folder"), "{refused}");
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn a_damaged_receipt_is_reported_and_repaired_by_an_install() {
    let _lock = lock().await;
    let (st, _rx, data) = state_with_data("damaged");
    let root = data.join("agents");
    let folder = root.join("codex");
    std::fs::create_dir_all(folder.join("1.6.0")).unwrap();
    std::fs::write(folder.join("1.6.0").join("codex.exe"), b"MZ").unwrap();
    // An entry that leaves its version folder is damage, not a managed copy.
    std::fs::write(folder.join("current.json"), json!({"version": "1.6.0", "entry": "../outside.exe"}).to_string()).unwrap();
    assert!(retinue_runtime::managed_entry(&root, "codex").is_none());
    let zip = zip_bytes(&[("codex.exe", b"MZ")]);
    let checksum = sha256_hex(&zip);
    let origin = serve_with(|origin| codex_routes(origin, &zip, &checksum)).await;
    let _origin = Origin::set(&origin);
    st.db.set_setting(&agent_install::mode_key("codex"), &json!("manage")).unwrap();
    let plan = agent_install::plan_reply(&st, "codex").await.unwrap()["plan"].clone();
    assert_eq!(plan["installed"]["damaged"], true);
    assert_eq!(plan["installed"]["version"], Value::Null, "a damaged receipt names no installed copy");
    let started = agent_install::rpc(&st, "runtime.install", &json!({
        "provider": "codex", "confirm": true, "version": plan["version"], "digestPrefix": plan["digestPrefix"],
    })).await.unwrap();
    let finished = wait_for_job(&st, started["jobId"].as_str().unwrap()).await;
    assert_eq!(finished["phase"], "done", "{finished}");
    let entry = retinue_runtime::managed_entry(&root, "codex").expect("the repaired receipt is whole");
    assert_eq!(entry.digest, checksum);
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn only_the_current_version_is_kept_and_one_in_use_is_left() {
    let root = temp("sweep");
    let folder = root.join("claude");
    for version in ["0.9.0", "2.0.0"] {
        std::fs::create_dir_all(folder.join(version)).unwrap();
        std::fs::write(folder.join(version).join("claude.exe"), b"MZ").unwrap();
    }
    #[cfg(windows)]
    let held = {
        use std::os::windows::fs::OpenOptionsExt as _;
        // Share mode 0: the file cannot be deleted while this handle is open.
        std::fs::OpenOptions::new().read(true).share_mode(0).open(folder.join("0.9.0").join("claude.exe")).unwrap()
    };
    let kept = agent_install::sweep_versions(&folder, &["2.0.0".to_owned()]);
    assert!(folder.join("2.0.0").is_dir(), "the current version stays");
    // `held` exists only on Windows, so the two halves are compiled apart.
    #[cfg(windows)]
    {
        assert_eq!(kept, vec!["0.9.0".to_owned()], "a file in use is left, and reported");
        assert!(folder.join("0.9.0").is_dir());
        drop(held);
    }
    #[cfg(not(windows))]
    {
        assert!(kept.is_empty());
        assert!(!folder.join("0.9.0").exists());
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// The owner, 26 December 2026: a new version starts once before the old one goes, and no
/// earlier version is kept.
#[cfg(unix)]
#[tokio::test]
async fn a_new_version_starts_once_before_the_old_one_goes() {
    let _lock = lock().await;
    let update = |tag: &'static str, program: &'static [u8]| async move {
        let (st, _rx, data) = state_with_data(tag);
        let folder = data.join("agents").join("codex");
        std::fs::create_dir_all(folder.join("1.5.0")).unwrap();
        std::fs::write(folder.join("1.5.0").join("codex.exe"), b"MZ").unwrap();
        std::fs::write(folder.join("current.json"), json!({"version": "1.5.0", "entry": "codex.exe", "digest": "old"}).to_string()).unwrap();
        // A crash between the two steps of an earlier try left this one, and it is replaced.
        std::fs::create_dir_all(folder.join("1.6.0")).unwrap();
        let checksum = sha256_hex(program);
        let origin = serve_with(|origin| codex_routes(origin, program, &checksum)).await;
        let _origin = Origin::set(&origin);
        st.db.set_setting(&agent_install::mode_key("codex"), &json!("manage")).unwrap();
        let plan = agent_install::plan_reply(&st, "codex").await.unwrap()["plan"].clone();
        let started = agent_install::rpc(&st, "runtime.install", &json!({"provider": "codex", "confirm": true, "version": plan["version"], "digestPrefix": plan["digestPrefix"]})).await.unwrap();
        let finished = wait_for_job(&st, started["jobId"].as_str().unwrap()).await;
        // The job's last word comes just before its sweep.
        for _ in 0..100 {
            if std::fs::read_dir(&folder).unwrap().flatten().filter(|entry| entry.path().is_dir()).count() == 1 { break; }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let current = retinue_runtime::managed_entry(&data.join("agents"), "codex").unwrap().version;
        let folders = ["1.5.0", "1.6.0"].map(|version| folder.join(version).is_dir());
        let _ = std::fs::remove_dir_all(&data);
        (finished, current, folders)
    };
    let (finished, current, folders) = update("starts", b"#!/bin/sh\n[ \"$1\" = --version ] && echo codex 1.6.0\n").await;
    assert_eq!((finished["phase"].as_str(), current.as_str(), folders), (Some("done"), "1.6.0", [false, true]), "{finished}");
    let (finished, current, folders) = update("stops", b"#!/bin/sh\nexit 1\n").await;
    assert_eq!((finished["phase"].as_str(), current.as_str(), folders), (Some("failed"), "1.5.0", [true, false]), "{finished}");
    assert_eq!(finished["error"], "The new version did not start on this computer, so it was removed. The version you have is unchanged.");
}

#[tokio::test]
async fn a_cancelled_install_writes_nothing_and_says_so() {
    let _lock = lock().await;
    let (st, _rx, data) = state_with_data("cancel");
    let zip = zip_bytes(&[("codex.exe", b"MZ")]);
    let checksum = sha256_hex(&zip);
    let origin = serve_with(|origin| {
        let mut routes = codex_routes(origin, &zip, &checksum);
        routes[1].1 = Reply::slow(zip.clone());
        routes
    })
    .await;
    let _origin = Origin::set(&origin);
    st.db.set_setting(&agent_install::mode_key("codex"), &json!("manage")).unwrap();
    let plan = agent_install::plan_reply(&st, "codex").await.unwrap()["plan"].clone();
    let started = agent_install::rpc(&st, "runtime.install", &json!({
        "provider": "codex", "confirm": true, "version": plan["version"], "digestPrefix": plan["digestPrefix"],
    })).await.unwrap();
    let job = started["jobId"].as_str().unwrap().to_owned();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let cancelled = agent_install::rpc(&st, "runtime.install.cancel", &json!({"jobId": job})).await.unwrap();
    assert_eq!(cancelled["cancellationRequested"], true);
    let finished = wait_for_job(&st, &job).await;
    assert_eq!(finished["phase"], "cancelled", "{finished}");
    assert_eq!(finished["error"], "The install was cancelled. Nothing was changed.");
    assert!(!data.join("agents").join("codex").join("current.json").exists());
    assert!(!data.join("agents").join("codex").join("1.6.0").exists());
    let _ = std::fs::remove_dir_all(&data);
}

#[tokio::test]
async fn an_install_needs_confirmation_and_the_plan_it_was_shown() {
    let _lock = lock().await;
    let (st, _rx, data) = state_with_data("consent");
    let zip = zip_bytes(&[("codex.exe", b"MZ")]);
    let checksum = sha256_hex(&zip);
    let origin = serve_with(|origin| codex_routes(origin, &zip, &checksum)).await;
    let _origin = Origin::set(&origin);
    st.db.set_setting(&agent_install::mode_key("codex"), &json!("manage")).unwrap();
    // No confirmation.
    let refused = agent_install::rpc(&st, "runtime.install", &json!({"provider": "codex"})).await.unwrap_err();
    assert!(refused.1.message.contains("confirm: true"), "{}", refused.1.message);
    // A version or digest the owner was not shown.
    for (version, digest) in [("1.5.9", checksum[..12].to_owned()), ("1.6.0", "000000000000".to_owned())] {
        let refused = agent_install::rpc(&st, "runtime.install", &json!({
            "provider": "codex", "confirm": true, "version": version, "digestPrefix": digest,
        })).await.unwrap_err();
        assert_eq!(refused.1.message, "The plan changed since it was shown. Review it again.");
    }
    // An unknown provider, and an unknown job.
    assert_eq!(agent_install::rpc(&st, "runtime.install.plan", &json!({"provider": "gemini"})).await.unwrap_err().1.code, "invalid_argument");
    assert_eq!(agent_install::rpc(&st, "runtime.install.status", &json!({"jobId": "nope"})).await.unwrap_err().1.code, "not_found");
    let _ = std::fs::remove_dir_all(&data);
}

#[tokio::test]
async fn auto_update_installs_without_a_second_card_only_from_the_consented_host() {
    let _lock = lock().await;
    let (st, _rx, data) = state_with_data("autoupdate");
    let zip = zip_bytes(&[("codex.exe", b"MZ")]);
    let checksum = sha256_hex(&zip);
    let origin = serve_with(|origin| codex_routes(origin, &zip, &checksum)).await;
    let _origin = Origin::set(&origin);
    st.db.set_setting(&agent_install::mode_key("codex"), &json!("manage")).unwrap();
    // With the switch off, a call that repeats nothing from the plan is refused.
    let refused = agent_install::rpc(&st, "runtime.install", &json!({"provider": "codex", "confirm": true})).await.unwrap_err();
    assert!(refused.1.message.contains("version and digestPrefix"), "{}", refused.1.message);
    // The switch on is not enough without a consent for this host...
    st.db.set_setting(&agent_install::auto_update_key("codex"), &json!(true)).unwrap();
    let refused = agent_install::rpc(&st, "runtime.install", &json!({"provider": "codex", "confirm": true})).await.unwrap_err();
    assert!(refused.1.message.contains("version and digestPrefix"), "{}", refused.1.message);
    // ...and a consent for a different host is a different card.
    st.db.set_setting(&agent_install::consent_key("codex"), &json!({"sourceHost": "downloads.claude.ai"})).unwrap();
    let refused = agent_install::rpc(&st, "runtime.install", &json!({"provider": "codex", "confirm": true})).await.unwrap_err();
    assert!(refused.1.message.contains("version and digestPrefix"), "{}", refused.1.message);
    // The same host, with the switch on: the plan's own version and digest are
    // installed, and the consent is renewed for that version.
    st.db.set_setting(&agent_install::consent_key("codex"), &json!({"sourceHost": "api.github.com", "version": "1.5.0"})).unwrap();
    let started = agent_install::rpc(&st, "runtime.install", &json!({"provider": "codex", "confirm": true})).await.unwrap();
    let finished = wait_for_job(&st, started["jobId"].as_str().unwrap()).await;
    assert_eq!(finished["phase"], "done", "{finished}");
    let entry = retinue_runtime::managed_entry(&data.join("agents"), "codex").expect("the auto-update installed");
    assert_eq!(entry.version, "1.6.0");
    assert_eq!(entry.digest, checksum);
    let consent = &st.db.settings().unwrap()[&agent_install::consent_key("codex")];
    assert_eq!(consent["version"], "1.6.0");
    assert_eq!(consent["sourceHost"], "api.github.com");
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn keep_up_to_date_compares_versions_and_never_installs_from_nothing() {
    assert!(agent_install::is_newer("1.6.0", Some("1.5.2")));
    assert!(agent_install::is_newer("2.1.330", Some("2.1.322 (Claude Code)")));
    assert!(agent_install::is_newer("0.160.0", Some("codex-cli 0.159.3")));
    assert!(agent_install::is_newer("1.10.0", Some("1.9.9")));
    assert!(!agent_install::is_newer("1.6.0", Some("1.6.0")));
    assert!(!agent_install::is_newer("1.6", Some("1.6.0")));
    assert!(!agent_install::is_newer("1.5.0", Some("1.6.0")));
    assert!(!agent_install::is_newer("1.6.0", None));
    assert!(!agent_install::is_newer("1.6.0", Some("unknown")));
}

#[tokio::test]
async fn keep_up_to_date_updates_only_a_copy_that_is_older_and_consented() {
    let _lock = lock().await;
    let (st, _rx, data) = state_with_data("autopass");
    let zip = zip_bytes(&[("codex.exe", b"MZ")]);
    let checksum = sha256_hex(&zip);
    let origin = serve_with(|origin| codex_routes(origin, &zip, &checksum)).await;
    let _origin = Origin::set(&origin);
    st.db.set_setting(&agent_install::mode_key("codex"), &json!("manage")).unwrap();
    st.db.set_setting(&agent_install::consent_key("codex"), &json!({"sourceHost": "api.github.com", "version": "1.5.0"})).unwrap();
    // The switch off: nothing happens.
    assert!(agent_install::auto_update_once(&st).await.is_empty());
    // On, but nothing installed yet: keep-up-to-date never installs a first copy.
    st.db.set_setting(&agent_install::auto_update_key("codex"), &json!(true)).unwrap();
    assert!(agent_install::auto_update_once(&st).await.is_empty());
    assert!(retinue_runtime::managed_entry(&data.join("agents"), "codex").is_none());
    // Once a copy is installed at the publisher's version, a pass has nothing to do.
    let plan = agent_install::rpc(&st, "runtime.install.plan", &json!({"provider": "codex"})).await.unwrap();
    let started = agent_install::rpc(&st, "runtime.install", &json!({"provider": "codex", "confirm": true, "version": plan["plan"]["version"], "digestPrefix": plan["plan"]["digestPrefix"]})).await.unwrap();
    let finished = wait_for_job(&st, started["jobId"].as_str().unwrap()).await;
    assert_eq!(finished["phase"], "done", "{finished}");
    assert!(agent_install::auto_update_once(&st).await.is_empty());
    let _ = std::fs::remove_dir_all(&data);
}

#[tokio::test]
async fn a_second_install_for_the_same_provider_joins_the_first() {
    let _lock = lock().await;
    let (st, _rx, data) = state_with_data("onejob");
    let zip = zip_bytes(&[("codex.exe", b"MZ")]);
    let checksum = sha256_hex(&zip);
    let origin = serve_with(|origin| {
        let mut routes = codex_routes(origin, &zip, &checksum);
        routes[1].1 = Reply::slow(zip.clone());
        routes
    })
    .await;
    let _origin = Origin::set(&origin);
    st.db.set_setting(&agent_install::mode_key("codex"), &json!("manage")).unwrap();
    let plan = agent_install::plan_reply(&st, "codex").await.unwrap()["plan"].clone();
    let params = json!({"provider": "codex", "confirm": true, "version": plan["version"], "digestPrefix": plan["digestPrefix"]});
    let first = agent_install::rpc(&st, "runtime.install", &params).await.unwrap();
    let second = agent_install::rpc(&st, "runtime.install", &params).await.unwrap();
    assert_eq!(first["jobId"], second["jobId"], "one install per provider");
    assert_eq!(second["joined"], true);
    let _ = agent_install::rpc(&st, "runtime.install.cancel", &json!({"jobId": first["jobId"]})).await;
    let _ = wait_for_job(&st, first["jobId"].as_str().unwrap()).await;
    let _ = std::fs::remove_dir_all(&data);
}

// ---------------------------------------------------------------------------
// Removing Retinue's own copy

#[tokio::test]
async fn remove_deletes_only_the_managed_copy() {
    let _lock = lock().await;
    let (st, _rx, data) = state_with_data("remove");
    let root = data.join("agents");
    let folder = root.join("codex");
    std::fs::create_dir_all(folder.join("1.6.0")).unwrap();
    std::fs::write(folder.join("1.6.0").join("codex.exe"), b"MZ").unwrap();
    std::fs::write(folder.join("current.json"), json!({"version": "1.6.0", "entry": "codex.exe", "digest": "abc"}).to_string()).unwrap();
    let refused = agent_install::rpc(&st, "runtime.install.remove", &json!({"provider": "codex"})).await.unwrap_err();
    assert!(refused.1.message.contains("confirm: true"), "{}", refused.1.message);
    let removed = agent_install::rpc(&st, "runtime.install.remove", &json!({"provider": "codex", "confirm": true})).await.unwrap();
    assert_eq!(removed["removed"], true);
    assert_eq!(removed["kept"], json!([]));
    assert!(!folder.exists(), "nothing of the managed copy is left");
    // Nothing left to remove is `not_found`, not a silent success.
    let again = agent_install::rpc(&st, "runtime.install.remove", &json!({"provider": "codex", "confirm": true})).await.unwrap_err();
    assert_eq!(again.1.code, "not_found");
    let _ = std::fs::remove_dir_all(&data);
}

// ---------------------------------------------------------------------------
// The owner's own copy

#[test]
fn the_owner_of_an_install_is_read_from_its_path() {
    let root = if cfg!(windows) { "C:/Users/someone" } else { "/home/someone" };
    // npm's own shape on each platform: shims beside the prefix on Windows, in
    // `<prefix>/bin` elsewhere (a Windows path on Linux has no prefix to find).
    let npm = PathBuf::from(if cfg!(windows) { format!("{root}/AppData/Roaming/npm/claude.cmd") } else { format!("{root}/.npm-global/bin/claude") });
    let winget = PathBuf::from(format!("{root}/AppData/Local/Microsoft/WinGet/Links/codex.exe"));
    let own = PathBuf::from(format!("{root}/.local/bin/claude"));
    let system = PathBuf::from(if cfg!(windows) { "C:/Program Files/nodejs/claude.cmd" } else { "/usr/local/lib/node_modules/claude" });
    assert_eq!(agent_install::classify(&npm), "npm");
    assert_eq!(agent_install::classify(&winget), "winget");
    assert_eq!(agent_install::classify(&own), "own");
    assert_eq!(agent_install::classify(&system), "system");
    // A system-wide install is refused with one sentence and never elevated.
    let row = agent_install::ROWS.iter().find(|row| row.provider == "claude").unwrap();
    let refused = agent_install::adopt_command(row, &system);
    assert_eq!(refused.refusal, Some("This install belongs to a system-wide package manager; Retinue will not raise an admin prompt."));
    assert!(refused.args.is_empty(), "nothing is run for a system-wide install");
    // The CLI's own updater when nothing else owns the copy.
    let own_command = agent_install::adopt_command(row, &own);
    assert_eq!(own_command.refusal, None);
    assert_eq!(own_command.args, vec!["update".to_owned()]);
    // A WinGet link without a checked package id is refused rather than guessed.
    let winget_command = agent_install::adopt_command(row, &winget);
    assert!(winget_command.refusal.is_some_and(|sentence| sentence.contains("WinGet")));
    // An npm global install under the user's profile runs npm itself.
    // It names the global folder the copy lives in, so the update lands on that
    // copy and not wherever the daemon's own npm would put it (T3 Code does too).
    let npm_command = agent_install::adopt_command(row, &npm);
    if retinue_runtime::resolve_command("npm").is_some() {
        assert_eq!(npm_command.refusal, None);
        let tail: Vec<&str> = npm_command.args.iter().map(String::as_str).rev().take(6).collect::<Vec<_>>().into_iter().rev().collect();
        let prefix = if cfg!(windows) { npm.parent() } else { npm.parent().and_then(std::path::Path::parent) }.unwrap().to_string_lossy().into_owned();
        assert_eq!(tail, vec!["install", "-g", "--prefix", prefix.as_str(), "--allow-scripts=@anthropic-ai/claude-code", "@anthropic-ai/claude-code@latest"]);
    } else {
        assert!(npm_command.refusal.is_some_and(|sentence| sentence.contains("npm")));
    }
}

#[test]
fn an_installs_owner_is_read_the_same_way_with_unix_paths() {
    // Whichever platform runs this test reads the same shapes: bun and npm under
    // the home folder, and a distro install under /usr or /opt.
    for (path, owner) in [
        ("/home/someone/.bun/bin/claude", "bun"),
        ("/home/someone/.local/share/pnpm/codex", "pnpm"),
        ("/home/someone/.volta/bin/codex", "volta"),
        ("/home/someone/.npm-global/bin/codex", "npm"),
        ("/usr/local/lib/node_modules/opencode/bin/opencode", "system"),
        ("/opt/claude/claude", "system"),
        ("/home/someone/.local/bin/grok", "own"),
    ] {
        assert_eq!(agent_install::classify(&PathBuf::from(path)), owner, "{path}");
    }
}

/// The 4 December 2026 bug: Codex installed by npm on Windows was refused as a
/// "system-wide" install, because the plan classified the `node.exe` its shim
/// launches (under Program Files) rather than the shim PATH found.
#[test]
fn an_npm_shim_is_classified_where_path_found_it_not_where_node_lives() {
    let shim = PathBuf::from("C:/Users/someone/AppData/Roaming/npm/codex.cmd");
    let node = PathBuf::from("C:/Program Files/nodejs/node.exe");
    assert_eq!(agent_install::classify(&shim), "npm");
    assert_eq!(agent_install::classify(&node), "system", "what a shim launches says nothing about who installed the CLI");
    let row = agent_install::ROWS.iter().find(|row| row.provider == "codex").unwrap();
    // The update plan is built from the platform's own shim shape: npm's shims
    // live in `<prefix>/bin` outside Windows.
    let found = if cfg!(windows) { shim.clone() } else { PathBuf::from("/home/someone/.npm-global/bin/codex") };
    let command = agent_install::adopt_command(row, &found);
    if retinue_runtime::resolve_command("npm").is_some() {
        assert_eq!(command.refusal, None, "an npm install of Codex is updated with npm");
        assert!(command.args.iter().any(|arg| arg == "@openai/codex@latest"), "{:?}", command.args);
    }
}

#[test]
fn each_cli_s_own_updater_runs_only_on_the_copy_its_installer_made() {
    let home = if cfg!(windows) { "C:/Users/someone" } else { "/home/someone" };
    let row = |provider: &str| agent_install::ROWS.iter().find(|row| row.provider == provider).unwrap();
    // Claude Code's native installer: `claude update`.
    let claude = agent_install::adopt_command(row("claude"), &PathBuf::from(format!("{home}/.local/bin/claude.exe")));
    assert_eq!((claude.refusal, claude.args.clone()), (None, vec!["update".to_owned()]));
    // A copy somewhere Retinue cannot name is refused, not guessed at.
    let stray = agent_install::adopt_command(row("claude"), &PathBuf::from(format!("{home}/tools/claude.exe")));
    assert!(stray.refusal.is_some_and(|sentence| sentence.contains("cannot tell")), "{:?}", stray.refusal);
    // Codex's standalone install finds itself through CODEX_HOME.
    let codex = agent_install::adopt_command(row("codex"), &PathBuf::from(format!("{home}/.codex/packages/standalone/0.174.0/codex.exe")));
    assert_eq!(codex.args, vec!["update".to_owned()]);
    assert_eq!(codex.env, vec![("CODEX_HOME", Some(format!("{home}/.codex")))]);
    // OpenCode's curl installer: the method named, HOME at the copy it replaces.
    let opencode = agent_install::adopt_command(row("opencode"), &PathBuf::from(format!("{home}/.opencode/bin/opencode")));
    assert_eq!(opencode.args, vec!["upgrade".to_owned(), "--method".to_owned(), "curl".to_owned()]);
    assert_eq!(opencode.env, vec![("HOME", Some(home.to_owned()))]);
    // Antigravity has no updater Retinue may run.
    let agy = agent_install::adopt_command(row("antigravity"), &PathBuf::from(format!("{home}/AppData/Local/agy/agy.exe")));
    assert!(agy.refusal.is_some());
}

#[test]
fn grok_build_updates_itself_and_a_script_install_keeps_its_home() {
    let row = agent_install::ROWS.iter().find(|row| row.provider == "grok").unwrap();
    let home = std::env::temp_dir().join(format!("retinue-grok-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(home.join("bin")).unwrap();
    std::fs::create_dir_all(home.join("downloads")).unwrap();
    let exe = home.join("bin").join(if cfg!(windows) { "grok.exe" } else { "grok" });
    std::fs::write(&exe, b"").unwrap();
    let script = agent_install::adopt_command(row, &exe);
    assert_eq!(script.refusal, None);
    assert_eq!(script.args, vec!["update".to_owned()]);
    let grok_home = script.env.iter().find(|(key, _)| *key == "GROK_HOME").and_then(|(_, value)| value.clone()).map(PathBuf::from);
    assert_eq!(grok_home.map(|path| path.canonicalize().unwrap()), Some(home.canonicalize().unwrap()));
    assert!(script.env.contains(&("npm_config_allow_scripts", Some("@xai-official/grok".to_owned()))));
    assert!(script.env.contains(&("npm_config_user_agent", None)), "a caller's npm user agent is removed");
    // An npm install is still Grok's own updater's to update, without a home.
    let npm = agent_install::adopt_command(row, &PathBuf::from("C:/Users/someone/AppData/Roaming/npm/grok.cmd"));
    assert_eq!(npm.args, vec!["update".to_owned()]);
    assert!(!npm.env.iter().any(|(key, _)| *key == "GROK_HOME"));
    // A system-wide copy is never touched.
    let system = agent_install::adopt_command(row, &PathBuf::from(if cfg!(windows) { "C:/Program Files/grok/grok.exe" } else { "/usr/bin/grok" }));
    assert!(system.refusal.is_some());
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn the_installer_s_progress_is_its_latest_clean_line() {
    // A progress bar redraws one line with \r; the latest redraw is the line.
    let (lines, rest) = agent_install::split_output_lines("", "added 1 package\r 10% \r 42% ");
    assert_eq!(lines, vec!["added 1 package".to_owned(), " 10% ".to_owned()]);
    assert_eq!(rest, " 42% ");
    // Colours and cursor moves are removed; a line cut inside an escape waits.
    assert_eq!(agent_install::progress_line("\u{1b}[32m✓\u{1b}[0m  Downloaded   2.1.340"), Some("✓ Downloaded 2.1.340".to_owned()));
    assert_eq!(agent_install::progress_line("Installing \u{1b}[3"), None);
    assert_eq!(agent_install::progress_line("   "), None);
    let long = agent_install::progress_line(&"x".repeat(500)).unwrap();
    assert_eq!(long.chars().count(), 200);
    assert!(long.ends_with('…'));
    // A failure shows the line naming the error, not the hint after it.
    let reason = agent_install::failure_line("Error: EACCES: permission denied\nTry running claude doctor\n", "Checking for updates\n");
    assert_eq!(reason, "Error: EACCES: permission denied");
    assert_eq!(agent_install::failure_line("", "one\nlast words\n"), "last words");
}

#[test]
fn the_managed_assets_are_the_ones_each_platform_publishes() {
    assert_eq!(agent_install::platform_assets(true), ("codex-x86_64-pc-windows-msvc.exe", "opencode-windows-x64"));
    assert_eq!(agent_install::platform_assets(false), ("codex-x86_64-unknown-linux-musl.tar.gz", "opencode-linux-x64"));
}

#[cfg(unix)]
#[test]
fn a_published_binary_is_made_executable() {
    use std::os::unix::fs::PermissionsExt;
    let folder = std::env::temp_dir().join(format!("retinue-exec-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&folder).unwrap();
    let binary = folder.join("claude");
    std::fs::write(&binary, b"#!/bin/sh\nexit 0\n").unwrap();
    std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o644)).unwrap();
    agent_install::make_executable(&binary);
    assert_ne!(std::fs::metadata(&binary).unwrap().permissions().mode() & 0o111, 0, "a managed copy can be launched");
    let _ = std::fs::remove_dir_all(&folder);
}

// ---------------------------------------------------------------------------
// The edges the module validates

#[test]
fn an_archive_name_never_becomes_a_path_outside_the_folder() {
    for good in ["codex.exe", "package/bin/codex.exe", "package\\bin\\codex.exe", "./codex.exe"] {
        assert!(agent_install::safe_entry_name(good).is_some(), "{good}");
    }
    for bad in ["../codex.exe", "/codex.exe", "C:/Windows/codex.exe", "package/../../codex.exe", "..\\codex.exe", "a\0b", ":"] {
        assert!(agent_install::safe_entry_name(bad).is_none(), "{bad:?}");
    }
}

#[test]
fn a_checksum_line_and_an_npm_integrity_are_read_the_way_the_publishers_write_them() {
    let hex = "f5defb6c403ee698f5b3f8886db473e55b78aac670a8ce03620a47f5f0aec57c";
    assert_eq!(agent_install::sums_lookup(&format!("{hex}  codex-x86_64-pc-windows-msvc.exe\n"), "codex-x86_64-pc-windows-msvc.exe"), Some(hex.to_owned()));
    assert_eq!(agent_install::sums_lookup(&format!("{hex} *codex-x86_64-pc-windows-msvc.exe\n"), "codex-x86_64-pc-windows-msvc.exe"), Some(hex.to_owned()));
    assert_eq!(agent_install::sums_lookup(&format!("{hex}  other.zip\n"), "codex-x86_64-pc-windows-msvc.exe"), None);
    assert_eq!(agent_install::sums_lookup("not a sums file", "x"), None);
    let bytes = b"the published tarball";
    let pin = agent_install::integrity_pin(&sha512_integrity(bytes)).expect("sha512 is read");
    assert_eq!(pin.algorithm, "sha512");
    assert_eq!(pin.prefix().len(), 12);
    assert_eq!(pin.hex, {
        use sha2::Digest as _;
        let digest = sha2::Sha512::digest(bytes);
        agent_install::hex_encode(&digest)
    });
    assert!(agent_install::integrity_pin("md5-deadbeef").is_none(), "an algorithm Retinue does not check is refused");
    assert!(agent_install::integrity_pin("sha512-not-base64").is_none());
}

#[test]
fn the_installer_own_last_line_is_redacted_and_bounded() {
    let line = agent_install::last_line("doing things\nnpm warn using --force\ntoken=deadbeefcafe in the way\n");
    assert!(line.len() <= 200);
    assert!(!line.contains("deadbeefcafe"), "a secret-shaped value is redacted: {line}");
    assert_eq!(agent_install::last_line("   \n\n"), "");
}

#[test]
fn a_url_is_allowed_only_over_https_from_a_named_host() {
    for url in [
        "https://downloads.claude.ai/claude-code-releases/stable",
        "https://registry.npmjs.org/opencode-ai/latest",
        "https://api.github.com/repos/openai/codex/releases/latest",
        "https://github.com/openai/codex/releases/download/rust-v0.171.0/codex.exe",
        "https://objects.githubusercontent.com/asset",
    ] {
        assert!(agent_install::allowed_url(&reqwest::Url::parse(url).unwrap()), "{url}");
    }
    for url in ["http://downloads.claude.ai/x", "https://example.com/x", "https://registry.npmjs.org.evil.example/x", "ftp://registry.npmjs.org/x"] {
        assert!(!agent_install::allowed_url(&reqwest::Url::parse(url).unwrap()), "{url}");
    }
}

#[test]
fn a_stored_choice_is_validated() {
    assert!(agent_install::validate_setting("agents.claude.mode", &json!("manage")).is_ok());
    assert!(agent_install::validate_setting("agents.claude.mode", &json!("adopt")).is_ok());
    assert!(agent_install::validate_setting("agents.claude.mode", &json!("maybe")).is_err());
    assert!(agent_install::validate_setting("agents.claude.autoUpdate", &json!(true)).is_ok());
    assert!(agent_install::validate_setting("agents.claude.autoUpdate", &json!("yes")).is_err());
    assert!(agent_install::validate_setting("agents.claude.consent", &json!({})).is_err(), "only the installer writes a consent");
    assert!(agent_install::validate_setting("agents.gemini.mode", &json!("manage")).is_err(), "an unknown provider");
    // A key outside `agents.` is not this module's business.
    assert!(agent_install::validate_setting("appearance.style", &json!("haze")).is_ok());
}

#[test]
fn an_install_is_never_reachable_from_a_device() {
    for method in ["runtime.install.plan", "runtime.install", "runtime.install.status", "runtime.install.cancel", "runtime.install.remove"] {
        let rule = policy::rule_for(method).unwrap_or_else(|| panic!("{method} has no tiers.json row"));
        assert_eq!(rule.class, MethodClass::Never, "{method}");
        assert_eq!(rule.min_tier, None, "{method}");
        // Exact rows, not a family wildcard: the parity test names them.
        assert_eq!(rule.method, method);
    }
    // The progress event never leaves the host.
    let dropped = policy::redact_event_for(&json!({"provider": "claude", "phase": "downloading", "version": "2.1.330", "bytesDone": 1, "bytesTotal": 2}), agent_install::EVENT);
    assert!(dropped.is_none(), "runtime.install.changed must be `drop` for every device");
}

#[test]
fn a_managed_copy_can_be_a_bare_file_a_zip_or_a_gzipped_tar() {
    let root = temp("kinds");
    std::fs::write(root.join("file.bin"), b"MZ bare").unwrap();
    let into = root.join("out");
    std::fs::create_dir_all(&into).unwrap();
    let name = agent_install::extract(&root.join("file.bin"), Kind::File, &into, &["claude.exe"], Some("win32-x64/claude.exe")).unwrap();
    assert_eq!(name, "claude.exe");
    assert_eq!(std::fs::read(into.join("claude.exe")).unwrap(), b"MZ bare");
    let archive = root.join("x.tgz");
    std::fs::write(&archive, tar_gz(&[("package/bin/opencode.exe", 0u8, b"MZ tar")])).unwrap();
    let name = agent_install::extract(&archive, Kind::TarGz, &into, &["opencode.exe"], None).unwrap();
    assert_eq!(name, "package/bin/opencode.exe");
    assert_eq!(std::fs::read(into.join("package").join("bin").join("opencode.exe")).unwrap(), b"MZ tar");
    // An archive without the executable is refused, not published empty.
    let empty = root.join("empty.zip");
    std::fs::write(&empty, zip_bytes(&[("readme.txt", b"nothing to run")])).unwrap();
    let refused = agent_install::extract(&empty, Kind::Zip, &into, &["codex.exe"], None).unwrap_err();
    assert!(refused.contains("did not contain"), "{refused}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_whole_codex_release_is_read_from_a_stub_document() {
    // The publisher reading itself, without an install: a GitHub release with a
    // digest field is the sha256 path Codex uses, and a sums file names the
    // asset the receipt pins.
    let text = "f5defb6c403ee698f5b3f8886db473e55b78aac670a8ce03620a47f5f0aec57c  codex-x86_64-pc-windows-msvc.exe\n";
    assert_eq!(agent_install::sums_lookup(text, "codex-x86_64-pc-windows-msvc.exe").unwrap().len(), 64);
}

// ---------------------------------------------------------------------------
// The update list and one button that installs it (3 December 2026)

/// Writes a managed copy the way `publish` does: a version folder plus the
/// receipt, which is all discovery (and therefore the update check) reads.
fn managed_copy(data: &std::path::Path, provider: &str, version: &str, entry: &str) {
    let folder = data.join("agents").join(provider);
    std::fs::create_dir_all(folder.join(version)).unwrap();
    std::fs::write(folder.join(version).join(entry), b"MZ the installed copy").unwrap();
    std::fs::write(folder.join("current.json"), json!({"version": version, "entry": entry, "digest": "abc"}).to_string()).unwrap();
}

/// Codex's release: one executably named asset with GitHub's own `digest` field.
fn codex_release_routes(origin: &str, version: &str, binary: &[u8], checksum: &str) -> Vec<(String, Reply)> {
    let asset = agent_install::platform_assets(true).0;
    let release = json!({
        "tag_name": format!("rust-v{version}"),
        "assets": [{
            "name": asset,
            "size": binary.len(),
            "browser_download_url": format!("{origin}/asset/codex.exe"),
            "digest": format!("sha256:{checksum}"),
        }],
    });
    vec![
        ("/repos/openai/codex/releases/latest".to_owned(), Reply::text(&release.to_string())),
        ("/asset/codex.exe".to_owned(), Reply::ok(binary.to_vec())),
    ]
}

/// OpenCode's release: npm's platform package, which is what a managed copy is.
fn opencode_routes(origin: &str, version: &str, tarball: &[u8]) -> Vec<(String, Reply)> {
    let platform = agent_install::platform_assets(true).1;
    let mut optional = serde_json::Map::new();
    optional.insert(platform.to_owned(), json!(version));
    let latest = json!({"version": version, "optionalDependencies": optional});
    let package = json!({"dist": {"integrity": sha512_integrity(tarball), "tarball": format!("{origin}/asset/opencode.tgz")}});
    vec![
        ("/opencode-ai/latest".to_owned(), Reply::text(&latest.to_string())),
        (format!("/{platform}/{version}"), Reply::text(&package.to_string())),
        ("/asset/opencode.tgz".to_owned(), Reply::ok(tarball.to_vec())),
    ]
}

/// Puts a live session with a running turn in the daemon's own two maps, so the
/// check (and an install-all) sees the provider as busy. No process is started.
async fn live_turn(st: &AppState, sid: &str, provider: &str) {
    let runtime = crate::RuntimeSpec { runtime_id: "rt-test".into(), provider: provider.into(), executable: PathBuf::from("fake"), args: vec![], cwd: None };
    let handle = crate::SessionHandle { session_id: sid.into(), provider_session_id: "native".into(), capabilities: retinue_agent_core::AgentCapabilities::default() };
    st.sessions.lock().await.insert(sid.into(), crate::ActiveSession { handle, runtime, adapter: st.adapters.codex.clone(), launch_approval_mode: crate::ApprovalMode::Ask });
    st.active_turns.lock().await.insert(sid.into(), format!("turn-{sid}"));
}

/// Polls the cached list until it holds `expected` rows.
async fn wait_for_updates(st: &AppState, expected: usize) -> Value {
    let deadline = Instant::now() + Duration::from_secs(25);
    loop {
        let answer = agent_install::rpc(st, "runtime.updates.list", &json!({})).await.unwrap();
        if answer["updates"].as_array().map(Vec::len) == Some(expected) {
            return answer;
        }
        assert!(Instant::now() < deadline, "the update list never settled at {expected}: {answer}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn an_update_list_is_empty_until_a_check_has_run() {
    let (st, _rx) = crate::phase2a_tests::state();
    let answer = agent_install::rpc(&st, "runtime.updates.list", &json!({})).await.unwrap();
    assert_eq!(answer, json!({"checkedAt": null, "updates": []}));
}

#[tokio::test]
async fn update_rows_share_the_running_jobs_progress_with_the_owner_only() {
    let _lock = lock().await;
    let (st, _rx, data) = state_with_data("updates-progress");
    managed_copy(&data, "codex", "0.130.0", "codex.exe");
    let binary = b"MZ the newer codex".to_vec();
    let origin = serve_with(|origin| {
        let mut routes = codex_release_routes(origin, "0.133.1", &binary, &sha256_hex(&binary));
        routes[1].1 = Reply::slow(binary.clone());
        routes
    })
    .await;
    let _origin = Origin::set(&origin);
    st.db.set_setting(&agent_install::mode_key("codex"), &json!("manage")).unwrap();
    st.db.set_setting(&agent_install::consent_key("codex"), &json!({"sourceHost":"api.github.com","version":"0.130.0"})).unwrap();
    let checked = agent_install::rpc(&st, "runtime.updates.check", &json!({})).await.unwrap();
    assert_eq!(checked["updates"][0]["job"], Value::Null, "no install has run yet");
    let plan = agent_install::plan_reply(&st, "codex").await.unwrap()["plan"].clone();
    let started = agent_install::rpc(&st, "runtime.install", &json!({
        "provider": "codex", "confirm": true, "version": plan["version"], "digestPrefix": plan["digestPrefix"],
    })).await.unwrap();
    let job_id = started["jobId"].as_str().unwrap();
    let listed = agent_install::rpc(&st, "runtime.updates.list", &json!({})).await.unwrap();
    let row = &listed["updates"][0];
    assert_eq!(row["job"]["jobId"], job_id, "{listed}");
    for key in ["startedAt", "phaseStartedAt", "lastActivityAt", "percent", "bytesPerSecond", "stalled", "log"] {
        assert!(row["job"].get(key).is_some(), "the row's job carries {key}: {listed}");
    }
    // A paired device reads the same list without the installer's progress or output.
    let remote = crate::router::dispatch_as(crate::router::DispatchOrigin::Remote, &st, "runtime.updates.list", json!({})).await.unwrap();
    assert_eq!(remote["updates"][0]["job"], Value::Null, "a paired device never reads the installer's progress or log");
    let finished = wait_for_job(&st, job_id).await;
    assert_eq!(finished["phase"], "done", "{finished}");
    let _ = std::fs::remove_dir_all(&data);
}

#[tokio::test]
async fn a_check_lists_only_an_installed_copy_that_is_older() {
    let _lock = lock().await;
    let (st, mut rx, data) = state_with_data("updates-list");
    managed_copy(&data, "codex", "0.130.0", "codex.exe");
    let binary = b"MZ the newer codex".to_vec();
    let origin = serve_with(|origin| codex_release_routes(origin, "0.133.1", &binary, &sha256_hex(&binary))).await;
    let _origin = Origin::set(&origin);
    st.db.set_setting(&agent_install::mode_key("codex"), &json!("manage")).unwrap();
    assert_eq!(agent_install::rpc(&st, "runtime.updates.list", &json!({})).await.unwrap()["updates"], json!([]), "nothing is listed before a check");

    let answer = agent_install::rpc(&st, "runtime.updates.check", &json!({})).await.unwrap();
    assert!(answer["checkedAt"].as_str().is_some_and(|at| at.contains('T')), "{answer}");
    assert_eq!(answer["updates"], json!([{
        "provider": "codex",
        "displayName": "Codex",
        "installedVersion": "0.130.0",
        "latestVersion": "0.133.1",
        "mode": "manage",
        "canUpdate": true,
        "blocked": "needs_consent",
        "reason": null,
        "consentHost": "api.github.com",
        "job": null,
    }]), "{answer}");

    // A list answers the same cached rows, and the event is the count alone.
    assert_eq!(agent_install::rpc(&st, "runtime.updates.list", &json!({})).await.unwrap(), answer);
    let mut seen = None;
    while let Ok(event) = rx.try_recv() {
        if event.event_type == agent_install::UPDATES_EVENT {
            seen = Some(event.payload);
        }
    }
    assert_eq!(seen, Some(json!({"count": 1})));

    // The owner updating once records consent for that host, so the next check
    // has nothing left to ask.
    st.db.set_setting(&agent_install::consent_key("codex"), &json!({"sourceHost": "api.github.com", "version": "0.130.0"})).unwrap();
    let answer = agent_install::rpc(&st, "runtime.updates.check", &json!({})).await.unwrap();
    assert_eq!(answer["updates"][0]["blocked"], Value::Null, "{answer}");
    assert_eq!(answer["updates"][0]["consentHost"], Value::Null);

    // A copy already at the publisher's version is not an update.
    managed_copy(&data, "codex", "0.133.1", "codex.exe");
    let answer = agent_install::rpc(&st, "runtime.updates.check", &json!({})).await.unwrap();
    assert_eq!(answer["updates"], json!([]), "{answer}");
    let _ = std::fs::remove_dir_all(&data);
}

#[tokio::test]
async fn a_check_that_cannot_read_a_publisher_omits_the_provider() {
    let _lock = lock().await;
    let (st, _rx, data) = state_with_data("updates-failed");
    managed_copy(&data, "codex", "0.130.0", "codex.exe");
    // The stub answers every publisher route with 404: the installed copy is
    // older than a release nobody can read, and it must not be reported current.
    let origin = serve_with(|_| Vec::new()).await;
    let _origin = Origin::set(&origin);
    st.db.set_setting(&agent_install::mode_key("codex"), &json!("manage")).unwrap();
    let answer = agent_install::rpc(&st, "runtime.updates.check", &json!({})).await.unwrap();
    assert!(answer["checkedAt"].as_str().is_some(), "a failed check still says when it ran: {answer}");
    assert_eq!(answer["updates"], json!([]), "a failure is never up to date: {answer}");
    let _ = std::fs::remove_dir_all(&data);
}

#[tokio::test]
async fn install_all_skips_a_running_turn_and_a_provider_without_consent() {
    let _lock = lock().await;
    let (st, _rx, data) = state_with_data("updates-skip");
    managed_copy(&data, "codex", "0.130.0", "codex.exe");
    managed_copy(&data, "opencode", "2.2.1", "opencode.exe");
    let binary = b"MZ the newer codex".to_vec();
    let origin = serve_with(|origin| {
        let mut routes = codex_release_routes(origin, "0.133.1", &binary, &sha256_hex(&binary));
        routes.extend(opencode_routes(origin, "2.2.9", b"the opencode tarball"));
        routes
    })
    .await;
    let _origin = Origin::set(&origin);
    st.db.set_setting(&agent_install::mode_key("codex"), &json!("manage")).unwrap();
    st.db.set_setting(&agent_install::mode_key("opencode"), &json!("manage")).unwrap();
    // Codex was updated from its release host once, and a bot is using it now.
    st.db.set_setting(&agent_install::consent_key("codex"), &json!({"sourceHost": "api.github.com", "version": "0.130.0"})).unwrap();
    live_turn(&st, "updates-codex-turn", "codex").await;

    let answer = agent_install::rpc(&st, "runtime.updates.check", &json!({})).await.unwrap();
    let rows = answer["updates"].as_array().unwrap().clone();
    assert_eq!(rows.len(), 2, "{answer}");
    assert_eq!((rows[0]["provider"].as_str(), rows[0]["blocked"].as_str()), (Some("codex"), Some("running_turn")), "{answer}");
    assert_eq!((rows[1]["provider"].as_str(), rows[1]["blocked"].as_str()), (Some("opencode"), Some("needs_consent")), "{answer}");
    assert_eq!(rows[1]["consentHost"], "registry.npmjs.org");

    let refused = agent_install::rpc(&st, "runtime.updates.installAll", &json!({})).await.unwrap_err();
    assert!(refused.1.message.contains("confirm: true"), "{}", refused.1.message);
    let reply = agent_install::rpc(&st, "runtime.updates.installAll", &json!({"confirm": true})).await.unwrap();
    assert_eq!(reply, json!({
        "started": [],
        "skipped": [
            {"provider": "codex", "reason": "running_turn"},
            {"provider": "opencode", "reason": "needs_consent"},
        ],
    }));
    // Nothing was installed and nothing was queued.
    assert_eq!(retinue_runtime::managed_entry(&data.join("agents"), "codex").unwrap().version, "0.130.0");
    let _ = std::fs::remove_dir_all(&data);
}

#[tokio::test]
async fn a_second_install_all_joins_the_first() {
    let _lock = lock().await;
    let (st, _rx, data) = state_with_data("updates-join");
    managed_copy(&data, "codex", "0.130.0", "codex.exe");
    let binary = b"MZ the newer codex".to_vec();
    let checksum = sha256_hex(&binary);
    let origin = serve_with(|origin| {
        let mut routes = codex_release_routes(origin, "0.133.1", &binary, &checksum);
        // A download slow enough that the second click lands while the first runs.
        routes[1].1 = Reply::slow(binary.clone());
        routes
    })
    .await;
    let _origin = Origin::set(&origin);
    st.db.set_setting(&agent_install::mode_key("codex"), &json!("manage")).unwrap();
    st.db.set_setting(&agent_install::consent_key("codex"), &json!({"sourceHost": "api.github.com", "version": "0.130.0"})).unwrap();
    let checked = agent_install::rpc(&st, "runtime.updates.check", &json!({})).await.unwrap();
    assert_eq!(checked["updates"][0]["blocked"], Value::Null, "{checked}");

    let first = agent_install::rpc(&st, "runtime.updates.installAll", &json!({"confirm": true})).await.unwrap();
    assert_eq!(first, json!({"started": ["codex"], "skipped": []}));
    let second = agent_install::rpc(&st, "runtime.updates.installAll", &json!({"confirm": true})).await.unwrap();
    assert_eq!(second, json!({"joined": true}), "one install-all at a time");

    // The run installs the new copy through the ordinary install path, then
    // re-checks, which leaves nothing waiting.
    let settled = wait_for_updates(&st, 0).await;
    assert!(settled["checkedAt"].as_str().is_some(), "{settled}");
    let entry = retinue_runtime::managed_entry(&data.join("agents"), "codex").unwrap();
    assert_eq!(entry.version, "0.133.1");
    assert_eq!(entry.digest, checksum);
    // A later press is a new run, not a join.
    let third = agent_install::rpc(&st, "runtime.updates.installAll", &json!({"confirm": true})).await.unwrap();
    assert_eq!(third, json!({"started": [], "skipped": []}));
    let _ = std::fs::remove_dir_all(&data);
}
