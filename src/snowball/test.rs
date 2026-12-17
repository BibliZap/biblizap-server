use actix_web::{ResponseError, body::to_bytes, http::StatusCode};

use super::{SnowballApiError, SnowballError, SnowballParameters};
use crate::corpus::CorpusError;

#[test]
fn exclusion_hashes_are_optional_in_api_requests() {
    let base = r#"{"output_max_size":"100","depth":2,"input_id_list":["10.1234/example"],"search_for":"Both"}"#;
    let request: SnowballParameters = serde_json::from_str(base).unwrap();
    assert!(request.exclude_corpus_hashes.is_empty());

    let with_hashes = r#"{"output_max_size":"100","depth":2,"input_id_list":["10.1234/example"],"search_for":"Both","exclude_corpus_hashes":["abc","def"]}"#;
    let request: SnowballParameters = serde_json::from_str(with_hashes).unwrap();
    assert_eq!(request.exclude_corpus_hashes, ["abc", "def"]);
}

#[actix_web::test]
async fn snowball_error_maps_validation_and_delegates_domain_errors() {
    let json_err = serde_json::from_str::<SnowballParameters>("{}").unwrap_err();
    let invalid_req = SnowballError::from(json_err);
    assert_eq!(
        SnowballApiError::from(&invalid_req),
        SnowballApiError::InvalidParameters
    );
    assert_eq!(invalid_req.status_code(), StatusCode::BAD_REQUEST);
    assert_eq!(
        to_bytes(invalid_req.error_response().into_body())
            .await
            .unwrap(),
        "Invalid search parameters"
    );
    assert!(invalid_req.to_string().contains("missing field"));

    for err in [
        SnowballError::InvalidIdFormat("oops".to_string()),
        SnowballError::TooManyIds(101),
        SnowballError::NoValidIds,
        SnowballError::from(CorpusError::InvalidExclusionHash),
        SnowballError::from(CorpusError::ExclusionCorpusNotFound),
    ] {
        assert_eq!(err.status_code(), StatusCode::BAD_REQUEST);
        assert_eq!(
            to_bytes(err.error_response().into_body()).await.unwrap(),
            err.to_string()
        );
    }
}
