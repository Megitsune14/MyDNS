use tokio::task::{JoinError, spawn_blocking};

const COST: u32 = 10;

#[derive(Debug, thiserror::Error)]
pub enum PasswordError {
    #[error("password: {0}")]
    Bcrypt(#[from] bcrypt::BcryptError),
    #[error("password: {0}")]
    Task(#[from] JoinError),
}

pub async fn hash(password: String) -> Result<String, PasswordError> {
    Ok(spawn_blocking(move || bcrypt::hash(password, COST)).await??)
}

pub async fn verify(password: String, hash: String) -> Result<bool, PasswordError> {
    Ok(spawn_blocking(move || bcrypt::verify(password, &hash)).await??)
}
