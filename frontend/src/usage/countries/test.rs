use super::{country_flag, country_name, ISO_COUNTRIES};
use crate::country_code::CountryCode;

#[test]
fn iso_country_table_is_strictly_sorted() {
    for pair in ISO_COUNTRIES.windows(2) {
        assert!(
            pair[0].0 < pair[1].0,
            "ISO_COUNTRIES out of order: {:?} >= {:?}",
            pair[0],
            pair[1]
        );
    }
}

#[test]
fn resolves_names_and_flags_cleanly() {
    assert_eq!(
        country_name(CountryCode::parse("FR").unwrap()),
        Some("France")
    );
    assert_eq!(
        country_name(CountryCode::parse("GB").unwrap()),
        Some("United Kingdom")
    );
    assert_eq!(
        country_name(CountryCode::parse("EU").unwrap()),
        Some("European Union")
    );
    assert_eq!(country_name(CountryCode::parse("A1").unwrap()), None);

    assert_eq!(
        country_flag(CountryCode::parse("FR").unwrap()).as_deref(),
        Some("🇫🇷")
    );
    assert_eq!(
        country_flag(CountryCode::parse("US").unwrap()).as_deref(),
        Some("🇺🇸")
    );
    assert_eq!(
        country_flag(CountryCode::parse("EU").unwrap()).as_deref(),
        Some("🇪🇺")
    );
    assert_eq!(country_flag(CountryCode::parse("AP").unwrap()), None);
    assert_eq!(country_flag(CountryCode::parse("A1").unwrap()), None);
}
