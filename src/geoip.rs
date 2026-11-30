//! Embedded IP-to-country geolocation database and country-code types.
//!
//! Source: `sapics/ip-location-db` (`user-country.mmdb`, PDDL-1.0 public domain).
//! To refresh the bundled database:
//! ```sh
//! curl -fsSL -o /tmp/user-country.mmdb \
//!   https://github.com/sapics/ip-location-db/releases/download/latest/user-country.mmdb
//! zstd -19 -f /tmp/user-country.mmdb -o data/user-country.mmdb.zst
//! ```

#[path = "../shared/country_code.rs"]
mod country_code;

pub use country_code::CountryCode;

/// `zstd`-compressed MaxMind-compatible MMDB (`user-country.mmdb`, IPv4 + IPv6).
#[allow(dead_code)]
pub const EMBEDDED_COUNTRY_MMDB_ZST: &[u8] = include_bytes!("../data/user-country.mmdb.zst");

impl<DB> sqlx::Type<DB> for CountryCode
where
    DB: sqlx::Database,
    str: sqlx::Type<DB>,
{
    fn type_info() -> DB::TypeInfo {
        <str as sqlx::Type<DB>>::type_info()
    }

    fn compatible(ty: &DB::TypeInfo) -> bool {
        <str as sqlx::Type<DB>>::compatible(ty)
    }
}

impl sqlx::postgres::PgHasArrayType for CountryCode {
    fn array_type_info() -> sqlx::postgres::PgTypeInfo {
        <&str as sqlx::postgres::PgHasArrayType>::array_type_info()
    }

    fn array_compatible(ty: &sqlx::postgres::PgTypeInfo) -> bool {
        <&str as sqlx::postgres::PgHasArrayType>::array_compatible(ty)
    }
}

impl<'q, DB> sqlx::Encode<'q, DB> for CountryCode
where
    DB: sqlx::Database,
    for<'a> &'a str: sqlx::Encode<'a, DB>,
{
    fn encode_by_ref(
        &self,
        buf: &mut <DB as sqlx::Database>::ArgumentBuffer,
    ) -> Result<sqlx::encode::IsNull, sqlx::error::BoxDynError> {
        <&str as sqlx::Encode<'_, DB>>::encode_by_ref(&self.as_str(), buf)
    }
}

impl<'r, DB> sqlx::Decode<'r, DB> for CountryCode
where
    DB: sqlx::Database,
    &'r str: sqlx::Decode<'r, DB>,
{
    fn decode(value: <DB as sqlx::Database>::ValueRef<'r>) -> Result<Self, sqlx::error::BoxDynError> {
        let raw = <&'r str as sqlx::Decode<'r, DB>>::decode(value)?;
        CountryCode::parse(raw)
            .ok_or_else(|| format!("invalid country_code in database: '{raw}'").into())
    }
}

#[cfg(test)]
mod tests {
    use super::{CountryCode, EMBEDDED_COUNTRY_MMDB_ZST};

    #[test]
    fn embedded_mmdb_decompresses_with_valid_header() {
        let decompressed =
            zstd::decode_all(EMBEDDED_COUNTRY_MMDB_ZST).expect("zstd decompression should succeed");
        let marker = b"\xab\xcd\xefMaxMind.com";
        assert!(
            decompressed.windows(marker.len()).any(|w| w == marker),
            "decompressed payload must contain MaxMind MMDB metadata marker"
        );
    }

    #[sqlx::test]
    async fn postgres_encode_decode_roundtrip(pool: sqlx::PgPool) -> Result<(), sqlx::Error> {
        let fr = CountryCode::parse("fr").unwrap();
        let none_code: Option<CountryCode> = None;

        sqlx::query(
            r#"
            INSERT INTO bbz_events (
                event_type,
                endpoint,
                request_started_ms,
                request_completed_ms,
                country_code
            )
            VALUES ('search_success', '/api', 1000, 1100, $1),
                   ('search_success', '/api', 2000, 2100, $2)
            "#,
        )
        .bind(Some(fr))
        .bind(none_code)
        .execute(&pool)
        .await?;

        let rows: Vec<Option<CountryCode>> = sqlx::query_scalar(
            r#"
            SELECT country_code
            FROM bbz_events
            ORDER BY request_started_ms ASC
            "#,
        )
        .fetch_all(&pool)
        .await?;

        assert_eq!(rows, vec![Some(fr), None]);

        Ok(())
    }
}
