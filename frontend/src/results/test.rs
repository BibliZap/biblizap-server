use super::Article;

#[test]
fn postcard_roundtrip_preserves_article_fields() {
    let articles = vec![
        Article {
            first_author: Some("Ada Lovelace".to_string()),
            year_published: Some(1843),
            journal: Some("Scientific Memoirs".to_string()),
            title: Some("Notes on the Analytical Engine".to_string()),
            summary: None,
            doi: Some("10.1234/notes".to_string()),
            pmid: None,
            citations: Some(42),
            score: Some(99),
        },
        Article {
            first_author: None,
            year_published: None,
            journal: None,
            title: Some("Untitled".to_string()),
            summary: Some("Abstract text".to_string()),
            doi: None,
            pmid: Some("12345678".to_string()),
            citations: None,
            score: Some(1),
        },
    ];

    let encoded = postcard::to_stdvec(&articles).unwrap();
    let decoded: Vec<Article> = postcard::from_bytes(&encoded).unwrap();
    assert_eq!(decoded, articles);
}
