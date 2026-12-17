use actix_web::{ResponseError, body::to_bytes, http::StatusCode};
use biblizap_rs::lens::{
    error::{LensApiErrorInfo, LensError},
    lensid::LensIdError,
};

use super::{BiblizapApiError, SerializationError};

#[actix_web::test]
async fn serialization_error_hides_internal_details() {
    let ser_err = SerializationError("secret buffer detail".to_string());
    assert_eq!(ser_err.status_code(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        to_bytes(ser_err.error_response().into_body())
            .await
            .unwrap(),
        "Internal server error"
    );
    assert!(ser_err.to_string().contains("secret buffer detail"));
}

#[actix_web::test]
async fn biblizap_api_error_strips_internal_details() {
    let missing = biblizap_rs::Error::from(LensError::NoArticlesFound);
    let missing_api = BiblizapApiError::from(&missing);
    assert_eq!(missing_api, BiblizapApiError::NoArticlesFound);
    assert_eq!(missing_api.status_code(), StatusCode::NOT_FOUND);
    assert_eq!(
        to_bytes(missing_api.error_response().into_body())
            .await
            .unwrap(),
        missing.to_string()
    );

    let lens_api = biblizap_rs::Error::from(LensError::LensApi(LensApiErrorInfo {
        status_code: 401,
        message: "secret key mismatch".to_string(),
    }));
    let projected = BiblizapApiError::from(&lens_api);
    assert_eq!(projected, BiblizapApiError::UpstreamUnavailable);
    assert_eq!(projected.status_code(), StatusCode::BAD_GATEWAY);
    assert_eq!(
        to_bytes(projected.error_response().into_body())
            .await
            .unwrap(),
        "Upstream service unavailable"
    );
    assert!(lens_api.to_string().contains("401"));

    let lens_id = biblizap_rs::Error::from(LensError::LensIDError(LensIdError::Not19Characters));
    let projected_id = BiblizapApiError::from(&lens_id);
    assert_eq!(projected_id, BiblizapApiError::InvalidIdentifier);
    assert_eq!(projected_id.status_code(), StatusCode::BAD_REQUEST);
    assert_eq!(
        to_bytes(projected_id.error_response().into_body())
            .await
            .unwrap(),
        "Invalid identifier"
    );

    let sql_err = biblizap_rs::Error::from(LensError::SqlxError(sqlx::Error::RowNotFound));
    let projected_sql = BiblizapApiError::from(&sql_err);
    assert_eq!(projected_sql, BiblizapApiError::InternalError);
    assert_eq!(
        projected_sql.status_code(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(
        to_bytes(projected_sql.error_response().into_body())
            .await
            .unwrap(),
        "Internal server error"
    );
}
