use std::collections::BTreeSet;
use std::env;
use std::fmt;
use std::path::PathBuf;

use ::config as conf;
use clap::Parser;
use serde::Deserialize;
use thiserror::Error;

use crate::db::{DEFAULT_DATABASE_URL, backend_label};

const DEFAULT_BIND: &str = "127.0.0.1";
const DEFAULT_PORT: u16 = 35642;

const KNOWN_CONFIG_KEYS: &[&str] = &[
    "lens_api_key",
    "database_url",
    "use_cache",
    "openalex_dump_path",
    "bind_address",
    "port",
];

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("Unable to load configuration: {0}")]
    Load(#[source] conf::ConfigError),
    #[error("Invalid configuration: {0}")]
    Deserialize(#[source] conf::ConfigError),
    #[error(
        "Lens API key is required via CLI (--lens-api-key), config file (lens_api_key), or BIBLIZAP_LENS_API_KEY env"
    )]
    MissingLensApiKey,
}

/// Configuration that can be loaded from `biblizap.toml`.
#[derive(Deserialize, Default)]
#[cfg_attr(test, derive(serde::Serialize))]
struct FileConfig {
    lens_api_key: Option<String>,
    database_url: Option<String>,
    use_cache: Option<bool>,
    openalex_dump_path: Option<PathBuf>,
    bind_address: Option<String>,
    port: Option<u16>,
}

/// Resolved startup configuration after merging CLI flags, config files, env vars, and defaults.
pub struct ServerConfig {
    pub bind_address: String,
    pub port: u16,
    pub lens_api_key: String,
    pub use_cache: bool,
    pub database_url: String,
    pub openalex_dump_path: Option<PathBuf>,
    pub searched_config_files: Vec<PathBuf>,
    pub loaded_config_files: Vec<PathBuf>,
}

impl fmt::Debug for ServerConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerConfig")
            .field("bind_address", &self.bind_address)
            .field("port", &self.port)
            .field("lens_api_key", &"<redacted>")
            .field("use_cache", &self.use_cache)
            .field(
                "database_url",
                &format!("<{} URL>", backend_label(&self.database_url)),
            )
            .field("openalex_dump_path", &self.openalex_dump_path)
            .field("searched_config_files", &self.searched_config_files)
            .field("loaded_config_files", &self.loaded_config_files)
            .finish()
    }
}

impl ServerConfig {
    /// Logs the discovered config source files and effective non-secret settings.
    pub fn log_startup_summary(&self) {
        if self.loaded_config_files.is_empty() {
            let searched: Vec<String> = self
                .searched_config_files
                .iter()
                .map(|path| path.display().to_string())
                .collect();
            tracing::info!(
                "No configuration file found (searched: {}); using env/CLI/defaults",
                searched.join(", ")
            );
        } else {
            let loaded: Vec<String> = self
                .loaded_config_files
                .iter()
                .map(|path| path.display().to_string())
                .collect();
            tracing::info!("Loaded configuration file(s): {}", loaded.join(", "));
        }

        let openalex = self
            .openalex_dump_path
            .as_ref()
            .map(|path| path.display().to_string());
        tracing::info!(
            bind_address = %self.bind_address,
            port = self.port,
            database_backend = backend_label(&self.database_url),
            use_cache = self.use_cache,
            lens_api_key = "<set>",
            openalex_dump_path = openalex.as_deref(),
            "Effective startup configuration"
        );
    }
}

/// Run an instance of BibliZap
#[derive(Parser, Clone)]
#[command(
    version,
    about,
    long_about = None,
    after_long_help = color_print::cstr!(
r#"<bold><underline>Configuration:</underline></bold>
Configuration files are searched in the following order:
    ./biblizap.toml
    Unix/macOS: $XDG_CONFIG_HOME/biblizap/biblizap.toml (or $HOME/.config/biblizap/biblizap.toml), then /etc/biblizap/biblizap.toml
    Windows: %APPDATA%\biblizap\biblizap.toml (or %USERPROFILE%\.config\biblizap\biblizap.toml), then %PROGRAMDATA%\biblizap\biblizap.toml

Use --config PATH to load only an explicit TOML file instead of searching.

Environment variables with the prefix BIBLIZAP_ are also read (e.g. BIBLIZAP_LENS_API_KEY).

Values available in the config:
    - bind_address
    - port
    - lens_api_key
    - database_url
    - use_cache
    - openalex_dump_path

Secrets: keep `biblizap.toml` file mode 600 when it contains API keys or database URLs.

CLI flags override config and env."#),
)]
pub struct Args {
    /// Explicit TOML configuration file; disables automatic file discovery
    #[arg(long)]
    pub config: Option<PathBuf>,

    /// Your Lens.org API key (optional; can come from config or env)
    #[arg(short, long)]
    pub lens_api_key: Option<String>,

    /// Database URL (default: sqlite://biblizap.db; supports sqlite:... and postgres://...)
    #[arg(short, long)]
    pub database_url: Option<String>,

    /// Disable database caching of Lens.org responses (enabled by default)
    #[arg(long)]
    pub no_cache: bool,

    /// Path to an OpenAlex gzipped JSON/JSONL dump file or dump directory
    #[arg(long)]
    pub openalex_dump_path: Option<PathBuf>,

    /// Address to bind the server (optional; overrides config)
    #[arg(short, long)]
    pub bind_address: Option<String>,

    /// Port on which to listen (optional; overrides config)
    #[arg(short, long)]
    pub port: Option<u16>,

    /// Log level for the application
    #[arg(short = 'L', long, default_value_t = tracing_subscriber::filter::LevelFilter::INFO)]
    pub log_level: tracing_subscriber::filter::LevelFilter,
}

fn non_empty_env(env_var: &impl Fn(&str) -> Option<String>, name: &str) -> Option<String> {
    env_var(name).filter(|value| !value.is_empty())
}

fn resolve_default_config_paths(
    is_windows: bool,
    env_var: impl Fn(&str) -> Option<String>,
) -> Vec<PathBuf> {
    let mut paths = Vec::new();

    if is_windows {
        // Precedence (lowest -> highest): %PROGRAMDATA%\biblizap -> %APPDATA%\biblizap (or %USERPROFILE%\.config\biblizap) -> .\biblizap.toml
        if let Some(program_data) = non_empty_env(&env_var, "PROGRAMDATA") {
            paths.push(
                PathBuf::from(program_data)
                    .join("biblizap")
                    .join("biblizap.toml"),
            );
        }
        if let Some(app_data) = non_empty_env(&env_var, "APPDATA") {
            paths.push(
                PathBuf::from(app_data)
                    .join("biblizap")
                    .join("biblizap.toml"),
            );
        } else if let Some(user_profile) = non_empty_env(&env_var, "USERPROFILE") {
            paths.push(
                PathBuf::from(user_profile)
                    .join(".config")
                    .join("biblizap")
                    .join("biblizap.toml"),
            );
        }
    } else {
        // Precedence (lowest -> highest): /etc/biblizap -> $XDG_CONFIG_HOME (or $HOME/.config) -> ./biblizap.toml
        paths.push(PathBuf::from("/etc/biblizap/biblizap.toml"));
        if let Some(xdg) = non_empty_env(&env_var, "XDG_CONFIG_HOME") {
            paths.push(PathBuf::from(xdg).join("biblizap").join("biblizap.toml"));
        } else if let Some(home) = non_empty_env(&env_var, "HOME") {
            paths.push(
                PathBuf::from(home)
                    .join(".config")
                    .join("biblizap")
                    .join("biblizap.toml"),
            );
        }
    }

    paths.push(PathBuf::from("biblizap.toml"));
    paths
}

fn config_file_paths(config_arg: Option<&PathBuf>) -> Vec<PathBuf> {
    if let Some(config_path) = config_arg {
        return vec![config_path.clone()];
    }

    resolve_default_config_paths(cfg!(windows), |key| env::var(key).ok())
}

fn unknown_config_keys<T: conf::Source>(source: &T) -> Result<Vec<String>, conf::ConfigError> {
    let entries = source.collect()?;
    let unknown: BTreeSet<String> = entries
        .into_keys()
        .filter(|key| !KNOWN_CONFIG_KEYS.contains(&key.as_str()))
        .collect();
    Ok(unknown.into_iter().collect())
}

fn warn_unknown_config_keys(paths: &[PathBuf]) {
    for path in paths {
        if !path.is_file() {
            continue;
        }
        let source = conf::File::from(path.clone()).required(false);
        match unknown_config_keys(&source) {
            Ok(keys) if !keys.is_empty() => {
                tracing::warn!(
                    path = %path.display(),
                    unknown_keys = %keys.join(", "),
                    "Unknown parameter(s) in configuration file (supported keys: {})",
                    KNOWN_CONFIG_KEYS.join(", ")
                );
            }
            Ok(_) => {}
            Err(error) => {
                tracing::debug!(
                    path = %path.display(),
                    %error,
                    "Skipped unknown-key check for configuration file"
                );
            }
        }
    }
}

fn load_from(
    args: &Args,
    searched_config_files: Vec<PathBuf>,
    require_files: bool,
    include_biblizap_env: bool,
    env_var: impl Fn(&str) -> Option<String>,
) -> Result<ServerConfig, ConfigError> {
    let mut builder = conf::Config::builder();
    for path in &searched_config_files {
        let source = conf::File::from(path.clone()).required(require_files);
        builder = builder.add_source(source);
    }
    if include_biblizap_env {
        builder = builder.add_source(
            conf::Environment::with_prefix("BIBLIZAP")
                .prefix_separator("_")
                .separator("__")
                .try_parsing(true),
        );
    }

    let settings = builder.build().map_err(ConfigError::Load)?;
    let file_cfg: FileConfig = settings
        .try_deserialize()
        .map_err(ConfigError::Deserialize)?;

    let loaded_config_files: Vec<PathBuf> = searched_config_files
        .iter()
        .filter(|path| path.is_file())
        .cloned()
        .collect();
    warn_unknown_config_keys(&loaded_config_files);

    let bind_address = args
        .bind_address
        .clone()
        .or(file_cfg.bind_address)
        .unwrap_or_else(|| DEFAULT_BIND.to_string());

    let port = args.port.or(file_cfg.port).unwrap_or(DEFAULT_PORT);

    // Lens API key: CLI -> config file -> env var -> error
    let lens_api_key = args
        .lens_api_key
        .clone()
        .or(file_cfg.lens_api_key)
        .or_else(|| env_var("BIBLIZAP_LENS_API_KEY"))
        .ok_or(ConfigError::MissingLensApiKey)?;

    let use_cache = !args.no_cache && file_cfg.use_cache.unwrap_or(true);

    let database_url = args
        .database_url
        .clone()
        .or(file_cfg.database_url)
        .or_else(|| env_var("DATABASE_URL"))
        .unwrap_or_else(|| DEFAULT_DATABASE_URL.to_string());

    let openalex_dump_path = args
        .openalex_dump_path
        .clone()
        .or(file_cfg.openalex_dump_path)
        .or_else(|| env_var("BIBLIZAP_OPENALEX_DUMP_PATH").map(PathBuf::from));

    Ok(ServerConfig {
        bind_address,
        port,
        lens_api_key,
        use_cache,
        database_url,
        openalex_dump_path,
        searched_config_files,
        loaded_config_files,
    })
}

/// Loads configuration files and environment variables, warns on unknown TOML keys,
/// and merges values with precedence `CLI > config/env > defaults`.
pub fn load(args: &Args) -> Result<ServerConfig, ConfigError> {
    let searched = config_file_paths(args.config.as_ref());
    load_from(args, searched, args.config.is_some(), true, |key| {
        env::var(key).ok()
    })
}

#[cfg(test)]
mod test;
