use actix_web::{App, body::to_bytes, http::StatusCode, test, web};
use biblizap_rs::Article;

use super::{FormatQuery, ResponseFormat, serialized_response};

fn sample_articles() -> Vec<Article> {
    vec![Article {
        first_author: Some("Ada Lovelace".to_string()),
        year_published: Some(1843),
        journal: Some("Scientific Memoirs".to_string()),
        title: Some("Notes on the Analytical Engine".to_string()),
        summary: None,
        doi: Some("10.1234/notes".to_string()),
        pmid: None,
        citations: Some(42),
        score: Some(99),
    }]
}

#[actix_web::test]
async fn format_query_defaults_to_postcard_and_accepts_json_override() {
    async fn echo_format(
        query: web::Query<FormatQuery>,
    ) -> Result<actix_web::HttpResponse, crate::error::SerializationError> {
        serialized_response(&sample_articles(), query.format)
    }

    let app = test::init_service(App::new().route("/api", web::get().to(echo_format))).await;

    let default_resp =
        test::call_service(&app, test::TestRequest::get().uri("/api").to_request()).await;
    assert_eq!(default_resp.status(), StatusCode::OK);
    assert_eq!(
        default_resp.headers().get("content-type").unwrap(),
        "application/octet-stream"
    );
    let bytes = to_bytes(default_resp.into_body()).await.unwrap();
    let decoded: Vec<Article> = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(decoded, sample_articles());

    let json_resp = test::call_service(
        &app,
        test::TestRequest::get()
            .uri("/api?format=json")
            .to_request(),
    )
    .await;
    assert_eq!(json_resp.status(), StatusCode::OK);
    assert_eq!(
        json_resp.headers().get("content-type").unwrap(),
        "application/json"
    );
    let json_bytes = to_bytes(json_resp.into_body()).await.unwrap();
    let json_decoded: Vec<Article> = serde_json::from_slice(&json_bytes).unwrap();
    assert_eq!(json_decoded, sample_articles());

    let postcard_resp = test::call_service(
        &app,
        test::TestRequest::get()
            .uri("/api?format=postcard")
            .to_request(),
    )
    .await;
    assert_eq!(postcard_resp.status(), StatusCode::OK);
    assert_eq!(
        postcard_resp.headers().get("content-type").unwrap(),
        "application/octet-stream"
    );

    let invalid_resp = test::call_service(
        &app,
        test::TestRequest::get().uri("/api?format=xml").to_request(),
    )
    .await;
    assert_eq!(invalid_resp.status(), StatusCode::BAD_REQUEST);
    assert_eq!(ResponseFormat::default(), ResponseFormat::Postcard);
}
