use std::io;
use std::sync::{Arc, Mutex};

use tracing_subscriber::fmt::MakeWriter;

use super::*;

#[test]
fn known_config_keys_matches_file_config_fields() {
    let serialized = serde_json::to_value(FileConfig::default()).unwrap();
    let struct_keys: BTreeSet<&str> = serialized
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let listed_keys: BTreeSet<&str> = KNOWN_CONFIG_KEYS.iter().copied().collect();
    assert_eq!(struct_keys, listed_keys);
}

#[test]
fn unknown_config_keys_detects_typos_and_ignores_valid_fields() {
    let valid = conf::File::from_str(
        r#"
bind_address = "127.0.0.1"
port = 35642
lens_api_key = "secret"
database_url = "sqlite://biblizap.db"
use_cache = true
openalex_dump_path = "/tmp/works.gz"
"#,
        conf::FileFormat::Toml,
    );
    assert!(unknown_config_keys(&valid).unwrap().is_empty());

    let invalid = conf::File::from_str(
        r#"
port = 35642
cache_backend_url = "postgres://localhost/cache"
typo_param = "oops"

[extra_section]
nested = true
"#,
        conf::FileFormat::Toml,
    );
    assert_eq!(
        unknown_config_keys(&invalid).unwrap(),
        vec![
            "cache_backend_url".to_string(),
            "extra_section".to_string(),
            "typo_param".to_string(),
        ]
    );
}

#[test]
fn warn_unknown_config_keys_logs_warning_for_toml_file() {
    #[derive(Clone, Default)]
    struct LogBuffer(Arc<Mutex<Vec<u8>>>);
    struct BufferWriter(Arc<Mutex<Vec<u8>>>);
    impl io::Write for BufferWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    impl<'a> MakeWriter<'a> for LogBuffer {
        type Writer = BufferWriter;
        fn make_writer(&'a self) -> Self::Writer {
            BufferWriter(Arc::clone(&self.0))
        }
    }
    struct TempFileGuard(PathBuf);
    impl Drop for TempFileGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    let path = TempFileGuard(std::env::temp_dir().join(format!(
        "biblizap-unknown-config-{}.toml",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )));
    std::fs::write(
        &path.0,
        "port = 35642\ncache_backend_url = \"postgres://old\"\nunknown_opt = 1\n",
    )
    .unwrap();

    let logs = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(logs.clone())
        .with_ansi(false)
        .with_max_level(tracing::Level::WARN)
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    warn_unknown_config_keys(&[path.0.clone(), PathBuf::from("/nonexistent/biblizap.toml")]);

    let captured = String::from_utf8(logs.0.lock().unwrap().clone()).unwrap();
    assert!(captured.contains("WARN"), "expected WARN log: {captured}");
    assert!(
        captured.contains("cache_backend_url, unknown_opt"),
        "expected unknown keys in log: {captured}"
    );
    assert!(
        captured.contains(&path.0.display().to_string()),
        "expected file path in log: {captured}"
    );
}

#[test]
fn database_url_and_use_cache_deserialize_from_toml() {
    let config: FileConfig = conf::Config::builder()
        .add_source(conf::File::from_str(
            r#"
database_url = "postgres://localhost/biblizap"
use_cache = false
"#,
            conf::FileFormat::Toml,
        ))
        .build()
        .unwrap()
        .try_deserialize()
        .unwrap();

    assert_eq!(
        config.database_url.as_deref(),
        Some("postgres://localhost/biblizap")
    );
    assert_eq!(config.use_cache, Some(false));
}
