use super::*;

#[test]
fn stack_size_and_parsing() {
    assert_eq!(std::mem::size_of::<CountryCode>(), 2);
    assert_eq!(CountryCode::parse("fr").unwrap().as_str(), "FR");
    assert_eq!(CountryCode::parse("US").unwrap().to_string(), "US");
    assert_eq!(CountryCode::parse("a1").unwrap().as_str(), "A1");

    assert!(CountryCode::parse("").is_none());
    assert!(CountryCode::parse("F").is_none());
    assert!(CountryCode::parse("FRA").is_none());
    assert!(CountryCode::parse("F!").is_none());
    assert!(CountryCode::parse("fr ").is_none());
    assert!(CountryCode::parse("🇫🇷").is_none());
}

#[test]
fn serde_roundtrip() {
    let code: CountryCode = "de".parse().unwrap();
    let json = serde_json::to_string(&code).unwrap();
    assert_eq!(json, "\"DE\"");

    let parsed: CountryCode = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, code);

    assert!(serde_json::from_str::<CountryCode>("\"USA\"").is_err());
}
