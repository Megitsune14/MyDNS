use aide::{
    OperationInput,
    generate::GenContext,
    openapi::{Operation, SecurityScheme},
};
use axum::{
    extract::FromRequestParts,
    http::{header::AUTHORIZATION, request::Parts},
};
use jsonwebtoken::{DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};

use super::{ApiError, ApiState};
use crate::model::Timestamp;

const TOKEN_LIFETIME_MS: i64 = 7 * Timestamp::DAY_MS;

#[derive(Serialize, Deserialize)]
struct Claims {
    sub: String,
    exp: i64,
}

pub struct Tokens {
    encoding: EncodingKey,
    decoding: DecodingKey,
}

impl Tokens {
    pub fn new(secret: &str) -> Result<Self, jsonwebtoken::errors::Error> {
        Ok(Self {
            encoding: EncodingKey::from_secret(secret.as_bytes())?,
            decoding: DecodingKey::from_secret(secret.as_bytes())?,
        })
    }

    pub(super) fn issue(&self, username: &str) -> Result<String, ApiError> {
        let expires = Timestamp::now().as_millis() + TOKEN_LIFETIME_MS;
        let claims = Claims {
            sub: username.into(),
            exp: expires / 1000,
        };
        encode(&Header::default(), &claims, &self.encoding).map_err(ApiError::internal)
    }

    pub fn username(&self, token: &str) -> Option<String> {
        decode::<Claims>(token, &self.decoding, &Validation::default())
            .ok()
            .map(|token| token.claims.sub)
    }
}

/// The name of the scheme in the OpenAPI document.
pub const SCHEME: &str = "session";

pub fn scheme() -> SecurityScheme {
    SecurityScheme::Http {
        scheme: "bearer".into(),
        bearer_format: Some("JWT".into()),
        description: None,
        extensions: Default::default(),
    }
}

/// The user of a valid session token. Handlers that ask for one are documented
/// as needing it.
pub struct CurrentUser(pub String);

impl OperationInput for CurrentUser {
    fn operation_input(_: &mut GenContext, operation: &mut Operation) {
        let requirement = [(SCHEME.into(), Vec::new())];
        operation.security.push(requirement.into_iter().collect());
    }
}

impl FromRequestParts<ApiState> for CurrentUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &ApiState) -> Result<Self, ApiError> {
        let token = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .filter(|token| !token.is_empty())
            .ok_or(ApiError::Unauthorized("Non autorisé"))?;
        state
            .tokens
            .username(token)
            .map(Self)
            .ok_or(ApiError::Unauthorized("Token invalide"))
    }
}
