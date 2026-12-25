use axum::Json;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct ApiResponse<T> {
    pub code: u16,
    pub message: String,
    pub data: Option<T>,
}

pub fn success<T: Serialize>(data: T) -> Json<ApiResponse<T>> {
    Json(ApiResponse {
        code: 200,
        message: "请求成功".to_string(),
        data: Some(data),
    })
}

pub fn success_with_message<T: Serialize>(
    message: impl Into<String>,
    data: T,
) -> Json<ApiResponse<T>> {
    Json(ApiResponse {
        code: 200,
        message: message.into(),
        data: Some(data),
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct PageData<T> {
    pub items: Vec<T>,
    pub total: u64,
    pub page: u64,
    pub size: u64,
}

impl<T> PageData<T> {
    pub fn new(items: Vec<T>, total: u64, page: u64, size: u64) -> Self {
        Self {
            items,
            total,
            page,
            size,
        }
    }
}

/// Clamp user supplied pagination values to safe bounds.
pub fn normalize_page(
    page: Option<u64>,
    size: Option<u64>,
    default_size: u64,
    max_size: u64,
) -> (u64, u64) {
    let page = page.unwrap_or(1).max(1);
    let size = size.unwrap_or(default_size).clamp(1, max_size);
    (page, size)
}
