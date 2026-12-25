use std::io::Cursor;

use axum::{
    Extension, Json,
    extract::{Multipart, State},
};
use image::{DynamicImage, ImageFormat, ImageReader, imageops::FilterType};
use nanoid::nanoid;
use sea_orm::{ActiveModelTrait, Set};
use serde::Serialize;

use crate::{
    auth::AuthUser,
    entity::media,
    error::{AppError, AppResult},
    response::{ApiResponse, success},
    state::AppState,
    utils::now,
};

#[derive(Debug, Serialize)]
pub struct UploadResponse {
    pub id: i64,
    pub url: String,
    pub thumbnail_url: String,
    pub medium_url: String,
    pub srcset: String,
    pub name: String,
    pub size: usize,
    pub original_size: usize,
    pub width: u32,
    pub height: u32,
}

struct ProcessedImage {
    data: Vec<u8>,
    thumbnail: Vec<u8>,
    medium: Vec<u8>,
    extension: &'static str,
    thumbnail_extension: &'static str,
    medium_extension: &'static str,
    mime: &'static str,
    width: u32,
    height: u32,
}

fn process_image(bytes: Vec<u8>) -> Result<ProcessedImage, String> {
    let format = image::guess_format(&bytes)
        .map_err(|_| "无法识别图片格式，只支持 JPG、PNG、GIF、WebP".to_string())?;
    if !matches!(
        format,
        ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::Gif | ImageFormat::WebP
    ) {
        return Err("只支持 JPG、PNG、GIF、WebP 图片".to_string());
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(12_000);
    limits.max_image_height = Some(12_000);
    limits.max_alloc = Some(256 * 1024 * 1024);
    let mut reader = ImageReader::new(Cursor::new(&bytes));
    reader.set_format(format);
    reader.limits(limits);
    let decoded = reader
        .decode()
        .map_err(|_| "图片已损坏、尺寸过大或无法解码".to_string())?;

    let (extension, thumbnail_extension, mime) = match format {
        ImageFormat::Jpeg => ("jpg", "png", "image/jpeg"),
        ImageFormat::Png => ("png", "png", "image/png"),
        ImageFormat::Gif => ("gif", "png", "image/gif"),
        ImageFormat::WebP => ("webp", "png", "image/webp"),
        _ => unreachable!(),
    };

    let thumbnail = decoded.thumbnail(480, 480);
    let mut thumb_cursor = Cursor::new(Vec::new());
    thumbnail
        .write_to(&mut thumb_cursor, ImageFormat::Png)
        .map_err(|_| "生成缩略图失败".to_string())?;

    // Animated GIFs are kept byte-for-byte; other formats are re-encoded and capped at 2560px.
    if format == ImageFormat::Gif {
        let width = decoded.width();
        let height = decoded.height();
        return Ok(ProcessedImage {
            data: bytes,
            thumbnail: thumb_cursor.into_inner(),
            medium: Vec::new(),
            extension,
            thumbnail_extension,
            medium_extension: extension,
            mime,
            width,
            height,
        });
    }

    let medium_decoded = decoded.thumbnail(960, 960);
    let mut medium_cursor = Cursor::new(Vec::new());
    match format {
        ImageFormat::Jpeg => {
            let rgb = medium_decoded.to_rgb8();
            let mut encoder =
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut medium_cursor, 82);
            encoder
                .encode_image(&DynamicImage::ImageRgb8(rgb))
                .map_err(|_| "生成中等尺寸 JPEG 失败".to_string())?;
        }
        ImageFormat::Png => medium_decoded
            .write_to(&mut medium_cursor, ImageFormat::Png)
            .map_err(|_| "生成中等尺寸 PNG 失败".to_string())?,
        ImageFormat::WebP => medium_decoded
            .write_to(&mut medium_cursor, ImageFormat::WebP)
            .map_err(|_| "生成中等尺寸 WebP 失败".to_string())?,
        _ => unreachable!(),
    }
    let resized = if decoded.width() > 2560 || decoded.height() > 2560 {
        decoded.resize(2560, 2560, FilterType::Lanczos3)
    } else {
        decoded
    };
    let width = resized.width();
    let height = resized.height();
    let data = match format {
        ImageFormat::Jpeg => {
            let rgb = resized.to_rgb8();
            let mut cursor = Cursor::new(Vec::new());
            let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut cursor, 85);
            encoder
                .encode_image(&DynamicImage::ImageRgb8(rgb))
                .map_err(|_| "JPEG 压缩失败".to_string())?;
            cursor.into_inner()
        }
        ImageFormat::Png => {
            let mut cursor = Cursor::new(Vec::new());
            resized
                .write_to(&mut cursor, ImageFormat::Png)
                .map_err(|_| "PNG 重编码失败".to_string())?;
            cursor.into_inner()
        }
        ImageFormat::WebP => {
            let mut cursor = Cursor::new(Vec::new());
            resized
                .write_to(&mut cursor, ImageFormat::WebP)
                .map_err(|_| "WebP 重编码失败".to_string())?;
            cursor.into_inner()
        }
        _ => unreachable!(),
    };

    Ok(ProcessedImage {
        data,
        thumbnail: thumb_cursor.into_inner(),
        medium: medium_cursor.into_inner(),
        extension,
        thumbnail_extension,
        medium_extension: extension,
        mime,
        width,
        height,
    })
}

fn public_media_url(state: &AppState, local: &str) -> String {
    match state.config.media_public_url.as_deref() {
        Some(base) => format!(
            "{}/{}",
            base.trim_end_matches('/'),
            local.trim_start_matches('/')
        ),
        None => local.to_string(),
    }
}

pub async fn upload(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    mut multipart: Multipart,
) -> AppResult<Json<ApiResponse<UploadResponse>>> {
    if !crate::services::features::effective(&state)
        .await?
        .uploads_enabled
    {
        return Err(AppError::Forbidden("文件上传功能已关闭".to_string()));
    }
    let mut file_data: Option<(Vec<u8>, String)> = None;
    while let Some(field) = multipart.next_field().await.map_err(|_| {
        AppError::BadRequest("上传表单解析失败，请使用 multipart/form-data 上传图片".to_string())
    })? {
        if field.name() != Some("file") {
            continue;
        }
        let original_name = field.file_name().unwrap_or("image").to_string();
        let bytes = field
            .bytes()
            .await
            .map_err(|_| AppError::PayloadTooLarge("图片读取失败或超过大小限制".to_string()))?;
        file_data = Some((bytes.to_vec(), original_name));
        break;
    }

    let (bytes, original_name) =
        file_data.ok_or_else(|| AppError::BadRequest("没有找到上传文件".to_string()))?;
    if bytes.is_empty() {
        return Err(AppError::BadRequest("不能上传空文件".to_string()));
    }
    if bytes.len() > state.config.max_upload_bytes {
        let limit_mb = state.config.max_upload_bytes / 1024 / 1024;
        return Err(AppError::PayloadTooLarge(format!(
            "图片不能超过 {limit_mb} MB"
        )));
    }
    let original_size = bytes.len();
    let processed = tokio::task::spawn_blocking(move || process_image(bytes))
        .await
        .map_err(|error| AppError::Internal(error.into()))?
        .map_err(AppError::BadRequest)?;

    tokio::fs::create_dir_all(&state.config.upload_dir)
        .await
        .map_err(|error| AppError::Internal(anyhow::anyhow!("创建上传目录失败: {error}")))?;
    let base = nanoid!(20);
    let stored_name = format!("{base}.{}", processed.extension);
    let thumb_name = format!("{base}-thumb.{}", processed.thumbnail_extension);
    let medium_name = format!("{base}-medium.{}", processed.medium_extension);
    let main_path = state.config.upload_dir.join(&stored_name);
    let thumb_path = state.config.upload_dir.join(&thumb_name);
    let medium_path = state.config.upload_dir.join(&medium_name);
    tokio::fs::write(&main_path, &processed.data)
        .await
        .map_err(|error| AppError::Internal(anyhow::anyhow!("保存上传文件失败: {error}")))?;
    tokio::fs::write(&thumb_path, &processed.thumbnail)
        .await
        .map_err(|error| AppError::Internal(anyhow::anyhow!("保存缩略图失败: {error}")))?;
    let medium_bytes: Vec<u8> = if processed.medium.is_empty() {
        processed.data.clone()
    } else {
        processed.medium
    };
    tokio::fs::write(&medium_path, &medium_bytes)
        .await
        .map_err(|error| AppError::Internal(anyhow::anyhow!("保存中等尺寸图片失败: {error}")))?;

    let url = public_media_url(&state, &format!("/uploads/{stored_name}"));
    let thumbnail_url = public_media_url(&state, &format!("/uploads/{thumb_name}"));
    let medium_url = public_media_url(&state, &format!("/uploads/{medium_name}"));
    let srcset = format!("{medium_url} 960w, {url} 2560w");
    let safe_original = std::path::Path::new(&original_name)
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("image")
        .chars()
        .take(120)
        .collect::<String>();

    let created = media::ActiveModel {
        id: sea_orm::NotSet,
        file_name: Set(stored_name),
        original_name: Set(safe_original.clone()),
        url: Set(url.clone()),
        thumbnail_url: Set(Some(thumbnail_url.clone())),
        medium_url: Set(Some(medium_url.clone())),
        mime_type: Set(processed.mime.to_string()),
        size_bytes: Set(processed.data.len() as i64),
        width: Set(processed.width as i32),
        height: Set(processed.height as i32),
        uploaded_by: Set(Some(auth.user.id)),
        created_at: Set(Some(now())),
    }
    .insert(&state.db)
    .await?;

    Ok(success(UploadResponse {
        id: created.id,
        url,
        thumbnail_url,
        medium_url,
        srcset,
        name: safe_original,
        size: processed.data.len(),
        original_size,
        width: processed.width,
        height: processed.height,
    }))
}

pub async fn delete_uploaded_url(state: &AppState, url: &str) {
    let relative = url.strip_prefix("/uploads/").or_else(|| {
        state
            .config
            .media_public_url
            .as_deref()
            .and_then(|base| url.strip_prefix(base.trim_end_matches('/')))
            .and_then(|value| value.strip_prefix("/uploads/"))
    });
    let Some(name) = relative else {
        return;
    };
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..") {
        return;
    }
    let _ = tokio::fs::remove_file(state.config.upload_dir.join(name)).await;
}
