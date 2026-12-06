use yew::prelude::*;

use crate::country_code::CountryCode;

use super::data::{format_int, CountryBreakdown};

const COLLAPSED_COUNTRY_LIMIT: usize = 10;

/// Sorted ISO 3166-1 alpha-2 country table plus common GeoIP region codes (`AP`, `EU`, `XK`).
const ISO_COUNTRIES: &[(&str, &str)] = &[
    ("AD", "Andorra"),
    ("AE", "United Arab Emirates"),
    ("AF", "Afghanistan"),
    ("AG", "Antigua & Barbuda"),
    ("AI", "Anguilla"),
    ("AL", "Albania"),
    ("AM", "Armenia"),
    ("AO", "Angola"),
    ("AP", "Asia-Pacific"),
    ("AQ", "Antarctica"),
    ("AR", "Argentina"),
    ("AS", "Samoa (American)"),
    ("AT", "Austria"),
    ("AU", "Australia"),
    ("AW", "Aruba"),
    ("AX", "Åland Islands"),
    ("AZ", "Azerbaijan"),
    ("BA", "Bosnia & Herzegovina"),
    ("BB", "Barbados"),
    ("BD", "Bangladesh"),
    ("BE", "Belgium"),
    ("BF", "Burkina Faso"),
    ("BG", "Bulgaria"),
    ("BH", "Bahrain"),
    ("BI", "Burundi"),
    ("BJ", "Benin"),
    ("BL", "St Barthelemy"),
    ("BM", "Bermuda"),
    ("BN", "Brunei"),
    ("BO", "Bolivia"),
    ("BQ", "Caribbean NL"),
    ("BR", "Brazil"),
    ("BS", "Bahamas"),
    ("BT", "Bhutan"),
    ("BV", "Bouvet Island"),
    ("BW", "Botswana"),
    ("BY", "Belarus"),
    ("BZ", "Belize"),
    ("CA", "Canada"),
    ("CC", "Cocos (Keeling) Islands"),
    ("CD", "Congo (Dem. Rep.)"),
    ("CF", "Central African Rep."),
    ("CG", "Congo (Rep.)"),
    ("CH", "Switzerland"),
    ("CI", "Côte d’Ivoire"),
    ("CK", "Cook Islands"),
    ("CL", "Chile"),
    ("CM", "Cameroon"),
    ("CN", "China"),
    ("CO", "Colombia"),
    ("CR", "Costa Rica"),
    ("CU", "Cuba"),
    ("CV", "Cape Verde"),
    ("CW", "Curaçao"),
    ("CX", "Christmas Island"),
    ("CY", "Cyprus"),
    ("CZ", "Czech Republic"),
    ("DE", "Germany"),
    ("DJ", "Djibouti"),
    ("DK", "Denmark"),
    ("DM", "Dominica"),
    ("DO", "Dominican Republic"),
    ("DZ", "Algeria"),
    ("EC", "Ecuador"),
    ("EE", "Estonia"),
    ("EG", "Egypt"),
    ("EH", "Western Sahara"),
    ("ER", "Eritrea"),
    ("ES", "Spain"),
    ("ET", "Ethiopia"),
    ("EU", "European Union"),
    ("FI", "Finland"),
    ("FJ", "Fiji"),
    ("FK", "Falkland Islands"),
    ("FM", "Micronesia"),
    ("FO", "Faroe Islands"),
    ("FR", "France"),
    ("GA", "Gabon"),
    ("GB", "United Kingdom"),
    ("GD", "Grenada"),
    ("GE", "Georgia"),
    ("GF", "French Guiana"),
    ("GG", "Guernsey"),
    ("GH", "Ghana"),
    ("GI", "Gibraltar"),
    ("GL", "Greenland"),
    ("GM", "Gambia"),
    ("GN", "Guinea"),
    ("GP", "Guadeloupe"),
    ("GQ", "Equatorial Guinea"),
    ("GR", "Greece"),
    ("GS", "South Georgia & the South Sandwich Islands"),
    ("GT", "Guatemala"),
    ("GU", "Guam"),
    ("GW", "Guinea-Bissau"),
    ("GY", "Guyana"),
    ("HK", "Hong Kong"),
    ("HM", "Heard Island & McDonald Islands"),
    ("HN", "Honduras"),
    ("HR", "Croatia"),
    ("HT", "Haiti"),
    ("HU", "Hungary"),
    ("ID", "Indonesia"),
    ("IE", "Ireland"),
    ("IL", "Israel"),
    ("IM", "Isle of Man"),
    ("IN", "India"),
    ("IO", "British Indian Ocean Territory"),
    ("IQ", "Iraq"),
    ("IR", "Iran"),
    ("IS", "Iceland"),
    ("IT", "Italy"),
    ("JE", "Jersey"),
    ("JM", "Jamaica"),
    ("JO", "Jordan"),
    ("JP", "Japan"),
    ("KE", "Kenya"),
    ("KG", "Kyrgyzstan"),
    ("KH", "Cambodia"),
    ("KI", "Kiribati"),
    ("KM", "Comoros"),
    ("KN", "St Kitts & Nevis"),
    ("KP", "Korea (North)"),
    ("KR", "Korea (South)"),
    ("KW", "Kuwait"),
    ("KY", "Cayman Islands"),
    ("KZ", "Kazakhstan"),
    ("LA", "Laos"),
    ("LB", "Lebanon"),
    ("LC", "St Lucia"),
    ("LI", "Liechtenstein"),
    ("LK", "Sri Lanka"),
    ("LR", "Liberia"),
    ("LS", "Lesotho"),
    ("LT", "Lithuania"),
    ("LU", "Luxembourg"),
    ("LV", "Latvia"),
    ("LY", "Libya"),
    ("MA", "Morocco"),
    ("MC", "Monaco"),
    ("MD", "Moldova"),
    ("ME", "Montenegro"),
    ("MF", "St Martin (French)"),
    ("MG", "Madagascar"),
    ("MH", "Marshall Islands"),
    ("MK", "North Macedonia"),
    ("ML", "Mali"),
    ("MM", "Myanmar (Burma)"),
    ("MN", "Mongolia"),
    ("MO", "Macau"),
    ("MP", "Northern Mariana Islands"),
    ("MQ", "Martinique"),
    ("MR", "Mauritania"),
    ("MS", "Montserrat"),
    ("MT", "Malta"),
    ("MU", "Mauritius"),
    ("MV", "Maldives"),
    ("MW", "Malawi"),
    ("MX", "Mexico"),
    ("MY", "Malaysia"),
    ("MZ", "Mozambique"),
    ("NA", "Namibia"),
    ("NC", "New Caledonia"),
    ("NE", "Niger"),
    ("NF", "Norfolk Island"),
    ("NG", "Nigeria"),
    ("NI", "Nicaragua"),
    ("NL", "Netherlands"),
    ("NO", "Norway"),
    ("NP", "Nepal"),
    ("NR", "Nauru"),
    ("NU", "Niue"),
    ("NZ", "New Zealand"),
    ("OM", "Oman"),
    ("PA", "Panama"),
    ("PE", "Peru"),
    ("PF", "French Polynesia"),
    ("PG", "Papua New Guinea"),
    ("PH", "Philippines"),
    ("PK", "Pakistan"),
    ("PL", "Poland"),
    ("PM", "St Pierre & Miquelon"),
    ("PN", "Pitcairn"),
    ("PR", "Puerto Rico"),
    ("PS", "Palestine"),
    ("PT", "Portugal"),
    ("PW", "Palau"),
    ("PY", "Paraguay"),
    ("QA", "Qatar"),
    ("RE", "Réunion"),
    ("RO", "Romania"),
    ("RS", "Serbia"),
    ("RU", "Russia"),
    ("RW", "Rwanda"),
    ("SA", "Saudi Arabia"),
    ("SB", "Solomon Islands"),
    ("SC", "Seychelles"),
    ("SD", "Sudan"),
    ("SE", "Sweden"),
    ("SG", "Singapore"),
    ("SH", "St Helena"),
    ("SI", "Slovenia"),
    ("SJ", "Svalbard & Jan Mayen"),
    ("SK", "Slovakia"),
    ("SL", "Sierra Leone"),
    ("SM", "San Marino"),
    ("SN", "Senegal"),
    ("SO", "Somalia"),
    ("SR", "Suriname"),
    ("SS", "South Sudan"),
    ("ST", "Sao Tome & Principe"),
    ("SV", "El Salvador"),
    ("SX", "St Maarten (Dutch)"),
    ("SY", "Syria"),
    ("SZ", "Eswatini (Swaziland)"),
    ("TC", "Turks & Caicos Is"),
    ("TD", "Chad"),
    ("TF", "French S. Terr."),
    ("TG", "Togo"),
    ("TH", "Thailand"),
    ("TJ", "Tajikistan"),
    ("TK", "Tokelau"),
    ("TL", "East Timor"),
    ("TM", "Turkmenistan"),
    ("TN", "Tunisia"),
    ("TO", "Tonga"),
    ("TR", "Turkey"),
    ("TT", "Trinidad & Tobago"),
    ("TV", "Tuvalu"),
    ("TW", "Taiwan"),
    ("TZ", "Tanzania"),
    ("UA", "Ukraine"),
    ("UG", "Uganda"),
    ("UM", "US minor outlying islands"),
    ("US", "United States"),
    ("UY", "Uruguay"),
    ("UZ", "Uzbekistan"),
    ("VA", "Vatican City"),
    ("VC", "St Vincent"),
    ("VE", "Venezuela"),
    ("VG", "Virgin Islands (UK)"),
    ("VI", "Virgin Islands (US)"),
    ("VN", "Vietnam"),
    ("VU", "Vanuatu"),
    ("WF", "Wallis & Futuna"),
    ("WS", "Samoa (western)"),
    ("XK", "Kosovo"),
    ("YE", "Yemen"),
    ("YT", "Mayotte"),
    ("ZA", "South Africa"),
    ("ZM", "Zambia"),
    ("ZW", "Zimbabwe"),
];

pub fn country_name(code: CountryCode) -> Option<&'static str> {
    ISO_COUNTRIES
        .binary_search_by_key(&code.as_str(), |(iso, _)| *iso)
        .ok()
        .map(|idx| ISO_COUNTRIES[idx].1)
}

pub fn country_flag(code: CountryCode) -> Option<String> {
    let raw = code.as_str();
    if matches!(raw, "AP" | "XX" | "ZZ") {
        return None;
    }
    let bytes = raw.as_bytes();
    if !(bytes[0].is_ascii_uppercase() && bytes[1].is_ascii_uppercase()) {
        return None;
    }
    let a = char::from_u32(0x1F1E6 + u32::from(bytes[0] - b'A'))?;
    let b = char::from_u32(0x1F1E6 + u32::from(bytes[1] - b'A'))?;
    Some(format!("{a}{b}"))
}

#[derive(Properties, PartialEq, Clone)]
pub struct CountryBreakdownProps {
    pub breakdown: CountryBreakdown,
    pub window_label: String,
}

#[function_component(CountryBreakdownSection)]
pub fn country_breakdown_section(
    CountryBreakdownProps {
        breakdown,
        window_label,
    }: &CountryBreakdownProps,
) -> Html {
    let show_all = use_state(|| false);
    let total = breakdown.total();
    if total == 0 {
        return html! {};
    }

    let country_count = breakdown.known.len();
    let max_known = breakdown
        .known
        .first()
        .map(|row| row.count)
        .unwrap_or(0)
        .max(1);

    let has_more = country_count > COLLAPSED_COUNTRY_LIMIT;
    let visible_len = if has_more && !*show_all {
        COLLAPSED_COUNTRY_LIMIT
    } else {
        country_count
    };

    let on_toggle_all = {
        let show_all = show_all.clone();
        Callback::from(move |_: MouseEvent| {
            show_all.set(!*show_all);
        })
    };

    let remaining_countries = country_count.saturating_sub(visible_len);
    let remaining_total: i64 = breakdown.known[visible_len..]
        .iter()
        .map(|row| row.count)
        .sum();

    let count_label = if country_count == 1 {
        "1 country".to_string()
    } else {
        format!("{country_count} countries")
    };

    html! {
        <div class="usage-surface p-3 p-md-4 mb-3">
            <div class="d-flex flex-wrap align-items-center justify-content-between gap-2 mb-3">
                <div>
                    <h2 class="h6 mb-1 d-flex align-items-center gap-2">
                        <i class="bi bi-globe-americas text-primary"></i>
                        <span>{"Geographic Breakdown"}</span>
                    </h2>
                    <div class="small text-body-secondary d-flex flex-wrap align-items-center gap-2">
                        <span>{ window_label }</span>
                        if country_count > 0 {
                            <span>{"·"}</span>
                            <span>{ count_label }</span>
                        }
                        if breakdown.unknown_total > 0 && breakdown.known_total > 0 {
                            <span class="badge text-bg-secondary">
                                { format!("{:.1}% located", (breakdown.known_total as f64 / total as f64) * 100.0) }
                            </span>
                        }
                    </div>
                </div>

                if has_more {
                    <button
                        type="button"
                        class="btn btn-sm btn-outline-secondary py-1 px-2"
                        onclick={on_toggle_all}
                    >
                        { if *show_all {
                            "Show top 10".to_string()
                        } else {
                            format!("Show all {country_count}")
                        } }
                    </button>
                }
            </div>

            if breakdown.known.is_empty() && breakdown.unknown_total > 0 {
                <p class="small text-body-secondary mb-2">
                    {"Country data is unavailable for searches in this window."}
                </p>
            }

            <div class="usage-country-list">
                { for breakdown.known[..visible_len].iter().enumerate().map(|(idx, row)| {
                    let label = country_name(row.code).unwrap_or_else(|| row.code.as_str());
                    let icon = match country_flag(row.code) {
                        Some(flag) => html! { <span class="usage-country-flag" aria-hidden="true">{ flag }</span> },
                        None => html! { <i class="bi bi-globe2 usage-country-icon" aria-hidden="true"></i> },
                    };
                    let bar_pct = (row.count as f64 / max_known as f64) * 100.0;
                    let share_pct = (row.count as f64 / total as f64) * 100.0;

                    render_country_row(CountryRowSpec {
                        key: row.code.as_str(),
                        rank: Some(idx + 1),
                        icon,
                        label,
                        iso_badge: Some(row.code.as_str()),
                        count: row.count,
                        share_pct,
                        bar_pct,
                        muted: false,
                        separated: false,
                    })
                }) }

                if remaining_total > 0 {
                    { render_country_row(CountryRowSpec {
                        key: "other-countries",
                        rank: None,
                        icon: html! { <i class="bi bi-three-dots usage-country-icon" aria-hidden="true"></i> },
                        label: &format!("Other {remaining_countries} countries"),
                        iso_badge: None,
                        count: remaining_total,
                        share_pct: (remaining_total as f64 / total as f64) * 100.0,
                        bar_pct: (remaining_total as f64 / max_known as f64) * 100.0,
                        muted: true,
                        separated: false,
                    }) }
                }

                if breakdown.unknown_total > 0 {
                    { render_country_row(CountryRowSpec {
                        key: "unknown-country",
                        rank: None,
                        icon: html! { <i class="bi bi-question-circle usage-country-icon" aria-hidden="true"></i> },
                        label: "Unknown",
                        iso_badge: None,
                        count: breakdown.unknown_total,
                        share_pct: (breakdown.unknown_total as f64 / total as f64) * 100.0,
                        bar_pct: if breakdown.known.is_empty() {
                            100.0
                        } else {
                            (breakdown.unknown_total as f64 / total as f64) * 100.0
                        },
                        muted: true,
                        separated: !breakdown.known.is_empty(),
                    }) }
                }
            </div>
        </div>
    }
}

struct CountryRowSpec<'a> {
    key: &'a str,
    rank: Option<usize>,
    icon: Html,
    label: &'a str,
    iso_badge: Option<&'a str>,
    count: i64,
    share_pct: f64,
    bar_pct: f64,
    muted: bool,
    separated: bool,
}

fn render_country_row(spec: CountryRowSpec<'_>) -> Html {
    let clamped_width = spec.bar_pct.clamp(0.0, 100.0);
    let min_width_px = if spec.count > 0 {
        "min-width: 4px;"
    } else {
        ""
    };
    let bar_style = format!("width: {:.2}%; {min_width_px}", clamped_width);
    let rank_text = spec
        .rank
        .map(|r| r.to_string())
        .unwrap_or_else(|| "·".to_string());

    html! {
        <div
            key={spec.key}
            class={classes!(
                "usage-country-row",
                spec.muted.then_some("is-muted"),
                spec.separated.then_some("is-separated"),
            )}
        >
            <div class="usage-country-meta">
                <span class="usage-country-rank usage-tabular">{ rank_text }</span>
                { spec.icon }
                <span class="usage-country-name text-truncate">{ spec.label }</span>
                if let Some(code) = spec.iso_badge {
                    <span class="usage-country-code">{ code }</span>
                }
            </div>
            <div class="usage-country-bar-track" aria-hidden="true">
                <div class={classes!("usage-country-bar-fill", spec.muted.then_some("is-muted"))} style={bar_style}></div>
            </div>
            <div class="usage-country-stats usage-tabular">
                <span class="fw-semibold">{ format_int(spec.count) }</span>
                <span class="usage-country-pct">{ format!("{:.1}%", spec.share_pct) }</span>
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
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
}
