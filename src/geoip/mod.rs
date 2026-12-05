//! Embedded IP-to-country geolocation database and country-code types.
//!
//! Source: `sapics/ip-location-db` (`user-country.mmdb`, PDDL-1.0 public domain).
//! To refresh the bundled database:
//! ```sh
//! curl -fsSL -o /tmp/user-country.mmdb \
//!   https://github.com/sapics/ip-location-db/releases/download/latest/user-country.mmdb
//! zstd -19 -f /tmp/user-country.mmdb -o data/user-country.mmdb.zst
//! ```

mod country_code;
mod error;
mod lookup;
mod request;

pub use country_code::CountryCode;
pub use error::GeoIpError;
pub use lookup::{init, lookup_country};
pub use request::request_country;
