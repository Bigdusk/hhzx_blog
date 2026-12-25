use axum::{Json, extract::State};
use serde::Serialize;

use crate::{
    error::AppResult,
    response::{ApiResponse, success},
    state::AppState,
};

#[derive(Serialize)]
pub struct HealthResponse {
    pub status: &'static str,
    pub version: &'static str,
}

pub async fn index() -> Json<ApiResponse<&'static str>> {
    success("Hhzx Blog API 正在运行")
}

pub async fn health(State(state): State<AppState>) -> AppResult<Json<ApiResponse<HealthResponse>>> {
    state.db.ping().await?;
    Ok(success(HealthResponse {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
    }))
}
