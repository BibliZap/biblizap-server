#[path = "../../../shared/article.rs"]
mod shared;

pub use shared::Article;

impl Article {
    /// Get a unique identifier for this article (DOI preferred, fallback to PMID).
    pub fn id(&self) -> Option<String> {
        self.doi.clone().or_else(|| self.pmid.clone())
    }

    /// Get a URL link for this article (DOI preferred, fallback to PubMed PMID).
    pub fn article_link(&self) -> Option<String> {
        self.doi
            .clone()
            .map(|d| format!("https://doi.org/{}", d))
            .or_else(|| {
                self.pmid
                    .clone()
                    .map(|p| format!("https://pubmed.ncbi.nlm.nih.gov/{}/", p))
            })
    }
}

impl Article {
    /// Checks if any field in the article matches the given pattern (case-insensitive).
    pub fn matches_global(&self, pattern: &str) -> bool {
        let pattern_lowercase = pattern.to_lowercase();
        self.doi
            .as_ref()
            .map_or(false, |x| x.to_lowercase().contains(&pattern_lowercase))
            | self
                .title
                .as_ref()
                .map_or(false, |x| x.to_lowercase().contains(&pattern_lowercase))
            | self
                .journal
                .as_ref()
                .map_or(false, |x| x.to_lowercase().contains(&pattern_lowercase))
            | self
                .summary
                .as_ref()
                .map_or(false, |x| x.to_lowercase().contains(&pattern_lowercase))
            | self
                .first_author
                .as_ref()
                .map_or(false, |x| x.to_lowercase().contains(&pattern_lowercase))
            | self
                .year_published
                .map_or(false, |x| x.to_string().contains(&pattern_lowercase))
            | self
                .score
                .map_or(false, |x| x.to_string().contains(&pattern_lowercase))
            | self
                .citations
                .map_or(false, |x| x.to_string().contains(&pattern_lowercase))
    }
}
