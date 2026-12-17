//! External health monitor for a BibliZap deployment.

use std::{
    error::Error,
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use clap::Parser;
use config as conf;
use lettre::{
    Message, SmtpTransport, Transport, message::Mailbox,
    transport::smtp::authentication::Credentials,
};
use reqwest::{Client, StatusCode, Url};
use serde::Deserialize;

#[derive(Parser)]
#[command(
    version,
    about = "Monitor BibliZap and send SMTP outage alerts",
    after_long_help = "Configuration search order when --config is omitted:\n    ./biblizap-monitor.toml\n    $XDG_CONFIG_HOME/biblizap-monitor/biblizap-monitor.toml\n      (falls back to $HOME/.config/biblizap-monitor/biblizap-monitor.toml)\n    /etc/biblizap-monitor/biblizap-monitor.toml\n\nBIBLIZAP_MONITOR_ environment variables override TOML values."
)]
struct Args {
    /// Explicit TOML configuration file; disables automatic file discovery
    #[arg(long)]
    config: Option<PathBuf>,
}

#[derive(Clone)]
struct Config {
    healthcheck_url: Url,
    check_interval: Duration,
    request_timeout: Duration,
    failure_threshold: u32,
    state_file: PathBuf,
    smtp: SmtpConfig,
}

#[derive(Clone)]
struct SmtpConfig {
    host: String,
    port: u16,
    username: String,
    password: String,
    tls_mode: TlsMode,
    timeout: Duration,
    from: Mailbox,
    recipients: Vec<Mailbox>,
}

#[derive(Deserialize)]
struct FileConfig {
    health: HealthFileConfig,
    state: StateFileConfig,
    smtp: SmtpFileConfig,
    alerts: AlertsFileConfig,
}

#[derive(Deserialize)]
struct StateFileConfig {
    file: PathBuf,
}

#[derive(Deserialize)]
struct HealthFileConfig {
    url: String,
    #[serde(default = "default_check_interval_seconds")]
    interval_seconds: u64,
    #[serde(default = "default_request_timeout_seconds")]
    timeout_seconds: u64,
    #[serde(default = "default_failure_threshold")]
    failure_threshold: u32,
}

#[derive(Deserialize)]
struct SmtpFileConfig {
    host: String,
    #[serde(default = "default_smtp_port")]
    port: u16,
    username: String,
    password: String,
    #[serde(default = "default_tls_mode")]
    tls_mode: String,
    #[serde(default = "default_smtp_timeout_seconds")]
    timeout_seconds: u64,
}

#[derive(Deserialize)]
struct AlertsFileConfig {
    from: String,
    to: Vec<String>,
}

#[derive(Clone, Copy)]
enum TlsMode {
    StartTls,
    Implicit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Notification {
    Outage,
    Recovery,
}

#[derive(Default)]
struct MonitorState {
    consecutive_failures: u32,
    last_known: Option<ServiceState>,
    state_dirty: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ServiceState {
    Up,
    Down,
}

#[derive(Deserialize)]
struct HealthResponse {
    status: String,
}

impl MonitorState {
    fn load(path: &Path) -> Result<Self, Box<dyn Error>> {
        let last_known = match fs::read_to_string(path) {
            Ok(value) => match value.trim() {
                "up" => Some(ServiceState::Up),
                "down" => Some(ServiceState::Down),
                value => return Err(format!("invalid monitor state '{value}'").into()),
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };

        Ok(Self {
            consecutive_failures: 0,
            last_known,
            state_dirty: false,
        })
    }

    fn save(&mut self, path: &Path) -> Result<(), Box<dyn Error>> {
        if !self.state_dirty {
            return Ok(());
        }
        let Some(last_known) = self.last_known else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        let temporary_path = path.with_extension("tmp");
        let value = match last_known {
            ServiceState::Up => "up\n",
            ServiceState::Down => "down\n",
        };
        fs::write(&temporary_path, value)?;
        fs::rename(temporary_path, path)?;
        self.state_dirty = false;
        Ok(())
    }

    fn observe(&mut self, healthy: bool, threshold: u32) -> Option<Notification> {
        if healthy {
            self.consecutive_failures = 0;
            return (self.last_known == Some(ServiceState::Down)).then_some(Notification::Recovery);
        }

        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        (self.consecutive_failures >= threshold && self.last_known != Some(ServiceState::Down))
            .then_some(Notification::Outage)
    }

    fn notification_sent(&mut self, notification: Notification) {
        self.last_known = Some(match notification {
            Notification::Outage => ServiceState::Down,
            Notification::Recovery => ServiceState::Up,
        });
        self.state_dirty = true;
    }

    fn record_initial_healthy_state(&mut self) {
        if self.last_known.is_none() {
            self.last_known = Some(ServiceState::Up);
            self.state_dirty = true;
        }
    }
}

impl Config {
    fn load(path: Option<PathBuf>) -> Result<Self, Box<dyn Error>> {
        let user_config_dir = std::env::var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                std::env::var("HOME")
                    .map(|home| PathBuf::from(home).join(".config"))
                    .unwrap_or_default()
            });

        let builder = conf::Config::builder();
        let builder = if let Some(path) = path {
            builder.add_source(conf::File::from(path))
        } else {
            builder
                .add_source(
                    conf::File::from(PathBuf::from("/etc/biblizap-monitor/biblizap-monitor.toml"))
                        .required(false),
                )
                .add_source(
                    conf::File::from(
                        user_config_dir
                            .join("biblizap-monitor")
                            .join("biblizap-monitor.toml"),
                    )
                    .required(false),
                )
                .add_source(
                    conf::File::from(PathBuf::from("biblizap-monitor.toml")).required(false),
                )
        };

        let file_config: FileConfig = builder
            .add_source(
                conf::Environment::with_prefix("BIBLIZAP_MONITOR")
                    .prefix_separator("_")
                    .separator("__")
                    .try_parsing(true),
            )
            .build()?
            .try_deserialize()?;

        Self::try_from(file_config)
    }

    fn try_from(file: FileConfig) -> Result<Self, Box<dyn Error>> {
        let healthcheck_url: Url = file.health.url.parse()?;
        if healthcheck_url.scheme() != "https" {
            return Err("health.url must use HTTPS".into());
        }
        let check_interval =
            checked_duration("health.interval_seconds", file.health.interval_seconds)?;
        let request_timeout =
            checked_duration("health.timeout_seconds", file.health.timeout_seconds)?;
        let failure_threshold = file.health.failure_threshold;
        if failure_threshold == 0 {
            return Err("health.failure_threshold must be at least 1".into());
        }

        let recipients = file
            .alerts
            .to
            .into_iter()
            .map(|address| address.parse())
            .collect::<Result<Vec<Mailbox>, _>>()?;
        if recipients.is_empty() {
            return Err("alerts.to must contain at least one email address".into());
        }

        let tls_mode = match file.smtp.tls_mode.to_ascii_lowercase().as_str() {
            "starttls" => TlsMode::StartTls,
            "implicit" => TlsMode::Implicit,
            value => {
                return Err(
                    format!("invalid smtp.tls_mode '{value}'; use starttls or implicit").into(),
                );
            }
        };

        Ok(Self {
            healthcheck_url,
            check_interval,
            request_timeout,
            failure_threshold,
            state_file: file.state.file,
            smtp: SmtpConfig {
                host: file.smtp.host,
                port: file.smtp.port,
                username: file.smtp.username,
                password: file.smtp.password,
                tls_mode,
                timeout: checked_duration("smtp.timeout_seconds", file.smtp.timeout_seconds)?,
                from: file.alerts.from.parse()?,
                recipients,
            },
        })
    }
}

const fn default_check_interval_seconds() -> u64 {
    30
}

const fn default_request_timeout_seconds() -> u64 {
    10
}

const fn default_failure_threshold() -> u32 {
    2
}

const fn default_smtp_port() -> u16 {
    587
}

fn default_tls_mode() -> String {
    "starttls".to_owned()
}

const fn default_smtp_timeout_seconds() -> u64 {
    10
}

fn checked_duration(name: &str, seconds: u64) -> Result<Duration, Box<dyn Error>> {
    if seconds == 0 {
        return Err(format!("{name} must be at least 1").into());
    }
    Ok(Duration::from_secs(seconds))
}

async fn check_health(client: &Client, url: &Url) -> Result<(), String> {
    let response = client
        .get(url.clone())
        .send()
        .await
        .map_err(|error| error.to_string())?;

    if response.status() != StatusCode::OK {
        return Err(format!(
            "health endpoint returned HTTP {}",
            response.status()
        ));
    }

    let health: HealthResponse = response
        .json()
        .await
        .map_err(|error| format!("invalid health response: {error}"))?;
    if health.status == "ok" {
        Ok(())
    } else {
        Err(format!(
            "health endpoint returned unexpected status '{}'",
            health.status
        ))
    }
}

async fn send_notification(config: &Config, notification: Notification) -> Result<(), String> {
    let smtp = config.smtp.clone();
    let healthcheck_url = config.healthcheck_url.to_string();

    tokio::task::spawn_blocking(move || {
        send_notification_blocking(&smtp, &healthcheck_url, notification)
    })
    .await
    .map_err(|error| format!("email task failed: {error}"))?
}

fn send_notification_blocking(
    smtp: &SmtpConfig,
    healthcheck_url: &str,
    notification: Notification,
) -> Result<(), String> {
    let (subject, body) = match notification {
        Notification::Outage => (
            "BibliZap health check failed",
            format!(
                "BibliZap is unavailable. The health check at {healthcheck_url} failed repeatedly."
            ),
        ),
        Notification::Recovery => (
            "BibliZap has recovered",
            format!(
                "BibliZap is available again. The health check at {healthcheck_url} succeeded."
            ),
        ),
    };

    let mut message = Message::builder().from(smtp.from.clone()).subject(subject);
    for recipient in &smtp.recipients {
        message = message.to(recipient.clone());
    }
    let message = message.body(body).map_err(|error| error.to_string())?;

    let builder = match smtp.tls_mode {
        TlsMode::StartTls => SmtpTransport::starttls_relay(&smtp.host),
        TlsMode::Implicit => SmtpTransport::relay(&smtp.host),
    };
    let credentials = Credentials::new(smtp.username.clone(), smtp.password.clone());
    let mailer = builder
        .map_err(|error| error.to_string())?
        .port(smtp.port)
        .credentials(credentials)
        .timeout(Some(smtp.timeout))
        .build();

    mailer.send(&message).map_err(|error| error.to_string())?;
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let args = Args::parse();
    env_logger::init();

    let config = Config::load(args.config)?;
    let client = Client::builder().timeout(config.request_timeout).build()?;
    let mut state = MonitorState::load(&config.state_file)?;
    let mut interval = tokio::time::interval(config.check_interval);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    log::info!(
        "Monitoring {} every {} seconds",
        config.healthcheck_url,
        config.check_interval.as_secs()
    );

    loop {
        interval.tick().await;

        let result = check_health(&client, &config.healthcheck_url).await;
        let healthy = result.is_ok();
        match &result {
            Ok(()) => log::debug!("Health check succeeded"),
            Err(error) => log::warn!("Health check failed: {error}"),
        }

        if let Some(notification) = state.observe(healthy, config.failure_threshold) {
            match send_notification(&config, notification).await {
                Ok(()) => {
                    state.notification_sent(notification);
                    log::info!("Sent {notification:?} notification");
                }
                Err(error) => {
                    // Leave the state unchanged so the next check retries the email.
                    log::error!("Unable to send {notification:?} notification: {error}");
                }
            }
        } else if healthy {
            state.record_initial_healthy_state();
        }

        if let Err(error) = state.save(&config.state_file) {
            // Keep the state dirty so persistence is retried after the next check.
            log::error!("Unable to persist monitor state: {error}");
        }
    }
}

#[cfg(test)]
mod test;
