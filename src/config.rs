use std::collections::BTreeSet;
use std::env;
use std::path::PathBuf;

use ::config as conf;
use clap::Parser;
use serde::Deserialize;

use crate::db::DEFAULT_DATABASE_URL;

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

/// Configuration that can be loaded from `biblizap.toml`.
#[derive(Debug, Deserialize, Default)]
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
}

/// Run an instance of BibliZap
#[derive(Parser, Debug, Clone)]
#[command(
    version,
    about,
    long_about = None,
    after_long_help = color_print::cstr!(
r#"<bold><underline>Configuration:</underline></bold>
Configuration files are searched in the following order:
    ./biblizap.toml
    $XDG_CONFIG_HOME/biblizap/biblizap.toml (falls back to $HOME/.config/biblizap/biblizap.toml)
    /etc/biblizap/biblizap.toml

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

fn config_file_paths(config_arg: Option<&PathBuf>) -> Vec<PathBuf> {
    if let Some(config_path) = config_arg {
        return vec![config_path.clone()];
    }

    // Precedence (highest -> lowest): ./biblizap.toml > $XDG_CONFIG_HOME/biblizap/biblizap.toml > /etc/biblizap/biblizap.toml
    // Use XDG_CONFIG_HOME if present, otherwise fall back to $HOME/.config.
    let user_config_dir = env::var("XDG_CONFIG_HOME").ok().unwrap_or_else(|| {
        let home = env::var("HOME").unwrap_or_default();
        format!("{home}/.config")
    });

    vec![
        PathBuf::from("/etc/biblizap/biblizap.toml"),
        PathBuf::from(format!("{user_config_dir}/biblizap/biblizap.toml")),
        PathBuf::from("biblizap.toml"),
    ]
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

/// Loads configuration files and environment variables, warns on unknown TOML keys,
/// and merges values with precedence `CLI > config/env > defaults`.
pub fn load(args: &Args) -> ServerConfig {
    let config_paths = config_file_paths(args.config.as_ref());
    let mut builder = conf::Config::builder();
    for path in &config_paths {
        let source = conf::File::from(path.clone()).required(args.config.is_some());
        builder = builder.add_source(source);
    }
    let settings = builder
        .add_source(
            conf::Environment::with_prefix("BIBLIZAP")
                .prefix_separator("_")
                .separator("__")
                .try_parsing(true),
        )
        .build()
        .unwrap_or_else(|error| {
            tracing::error!("Unable to load configuration: {error}");
            std::process::exit(1);
        });

    let file_cfg: FileConfig = settings.try_deserialize().unwrap_or_else(|error| {
        tracing::error!("Invalid configuration: {error}");
        std::process::exit(1);
    });

    warn_unknown_config_keys(&config_paths);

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
        .or_else(|| env::var("BIBLIZAP_LENS_API_KEY").ok())
        .unwrap_or_else(|| {
            tracing::error!(
                "Lens API key is required via CLI, config file, or BIBLIZAP_LENS_API_KEY env"
            );
            std::process::exit(1);
        });

    let use_cache = !args.no_cache && file_cfg.use_cache.unwrap_or(true);

    let database_url = args
        .database_url
        .clone()
        .or(file_cfg.database_url)
        .or_else(|| env::var("DATABASE_URL").ok())
        .unwrap_or_else(|| DEFAULT_DATABASE_URL.to_string());

    let openalex_dump_path = args
        .openalex_dump_path
        .clone()
        .or(file_cfg.openalex_dump_path)
        .or_else(|| {
            env::var("BIBLIZAP_OPENALEX_DUMP_PATH")
                .ok()
                .map(PathBuf::from)
        });

    ServerConfig {
        bind_address,
        port,
        lens_api_key,
        use_cache,
        database_url,
        openalex_dump_path,
    }
}

#[cfg(test)]
mod test;
