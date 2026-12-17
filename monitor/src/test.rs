use super::*;

fn valid_file_config() -> FileConfig {
    FileConfig {
        health: HealthFileConfig {
            url: "https://example.com/health".to_owned(),
            interval_seconds: 30,
            timeout_seconds: 10,
            failure_threshold: 2,
        },
        state: StateFileConfig {
            file: "/tmp/biblizap-monitor-test-state".into(),
        },
        smtp: SmtpFileConfig {
            host: "smtp.example.com".to_owned(),
            port: 587,
            username: "monitor".to_owned(),
            password: "secret".to_owned(),
            tls_mode: "starttls".to_owned(),
            timeout_seconds: 10,
        },
        alerts: AlertsFileConfig {
            from: "monitor@example.com".to_owned(),
            to: vec!["owner@example.com".to_owned()],
        },
    }
}

#[test]
fn alerts_after_threshold_and_then_on_recovery() {
    let mut state = MonitorState::default();

    assert_eq!(state.observe(false, 2), None);
    assert_eq!(state.observe(false, 2), Some(Notification::Outage));
    state.notification_sent(Notification::Outage);
    assert_eq!(state.observe(false, 2), None);
    assert_eq!(state.observe(true, 2), Some(Notification::Recovery));
    state.notification_sent(Notification::Recovery);
    assert_eq!(state.observe(true, 2), None);
}

#[test]
fn retries_a_notification_that_was_not_sent() {
    let mut state = MonitorState::default();

    assert_eq!(state.observe(false, 1), Some(Notification::Outage));
    assert_eq!(state.observe(false, 1), Some(Notification::Outage));
}

#[test]
fn parses_structured_configuration() {
    let file: FileConfig = conf::Config::builder()
        .add_source(conf::File::from_str(
            r#"
            [health]
            url = "https://example.com/health"

            [state]
            file = "/tmp/biblizap-monitor-test-state"

            [smtp]
            host = "smtp.example.com"
            username = "monitor"
            password = "secret"

            [alerts]
            from = "monitor@example.com"
            to = ["owner@example.com"]
            "#,
            conf::FileFormat::Toml,
        ))
        .build()
        .unwrap()
        .try_deserialize()
        .unwrap();

    let config = Config::try_from(file).unwrap();
    assert_eq!(config.check_interval, Duration::from_secs(30));
    assert_eq!(config.request_timeout, Duration::from_secs(10));
    assert_eq!(config.failure_threshold, 2);
    assert_eq!(config.smtp.port, 587);
}

#[test]
fn known_outage_is_not_alerted_again_after_reload() {
    let state_file =
        std::env::temp_dir().join(format!("biblizap-monitor-state-{}", std::process::id()));
    let mut state = MonitorState::default();
    state.notification_sent(Notification::Outage);
    state.save(&state_file).unwrap();

    let mut reloaded = MonitorState::load(&state_file).unwrap();
    assert_eq!(reloaded.observe(false, 1), None);
    assert_eq!(reloaded.observe(true, 1), Some(Notification::Recovery));

    fs::remove_file(state_file).unwrap();
}

#[test]
fn rejects_plaintext_smtp() {
    let mut file = valid_file_config();
    file.smtp.tls_mode = "none".to_owned();

    assert!(Config::try_from(file).is_err());
}

#[test]
fn rejects_insecure_health_url() {
    let mut file = valid_file_config();
    file.health.url = "http://example.com/health".to_owned();

    assert!(Config::try_from(file).is_err());
}
