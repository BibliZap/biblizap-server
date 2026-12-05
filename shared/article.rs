use serde::{Deserialize, Serialize};

/// Represents an article with core bibliographic information.
///
/// Shared between `biblizap-rs` and `biblizap-frontend` so backend responses and
/// frontend deserialization always share a single field layout.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct Article {
    pub first_author: Option<String>,
    pub year_published: Option<i32>,
    pub journal: Option<String>,
    pub title: Option<String>,
    pub summary: Option<String>,
    pub doi: Option<String>,
    pub pmid: Option<String>,
    pub citations: Option<i32>,
    pub score: Option<i32>,
}
