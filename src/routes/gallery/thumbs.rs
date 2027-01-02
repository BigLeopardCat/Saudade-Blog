//! On-demand disk-cached gallery thumbnails for fast grid rendering.
use super::storage;
use crate::{routes::AppState, utils::upload_dir};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use sha2::{Digest, Sha256};
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Semaphore;

const MAX_EDGE: u32 = 400;
const SMALL_PASSTHROUGH_BYTES: usize = 32 * 1024;
const JPEG_QUALITY: u8 = 82;
const MEDIA_RESIZE_JPEG_QUALITY: u8 = 88;
const IMMUTABLE_CACHE_CONTROL: &str = "public, max-age=31536000, immutable";
pub const ALLOWED_MEDIA_WIDTHS: &[u32] = &[480, 960, 1440];

static DECODE_SLOTS: Semaphore = Semaphore::const_new(4);

pub fn thumb_url(id: i32, version: &str) -> String {
    let tag: String = version
        .chars()
        .take(12)
        .filter(|c| c.is_ascii_hexdigit())
        .collect();
    if tag.is_empty() {
        format!("/api/public/gallery/thumbs/{id}")
    } else {
        format!("/api/public/gallery/thumbs/{id}?v={tag}")
    }
}

fn cache_key(loc: &storage::Location) -> String {
    let mut hasher = Sha256::new();
    hasher.update(loc.storage.as_str().as_bytes());
    hasher.update(b"\0");
    hasher.update(loc.scope.as_bytes());
    hasher.update(b"\0");
    if let Some(bucket) = &loc.bucket {
        hasher.update(bucket.as_bytes());
    }
    hasher.update(b"\0");
    hasher.update(loc.key.as_bytes());
    hex::encode(hasher.finalize())
}

fn thumbs_dir() -> PathBuf {
    upload_dir().join(".thumbs")
}

fn etag_matches(headers: &HeaderMap, expected: &str) -> bool {
    headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|raw| {
            raw.split(',').map(str::trim).any(|tag| {
                tag == "*"
                    || tag == expected
                    || tag.trim_start_matches("W/") == expected.trim_start_matches("W/")
            })
        })
}

fn response_with_headers(
    bytes: Vec<u8>,
    content_type: &'static str,
    etag: &str,
    cache_control: &'static str,
) -> Response {
    (
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(content_type)),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static(cache_control),
            ),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
            (
                header::ETAG,
                HeaderValue::from_str(etag)
                    .unwrap_or_else(|_| HeaderValue::from_static("\"thumb\"")),
            ),
        ],
        bytes,
    )
        .into_response()
}

fn sniff_content_type(bytes: &[u8]) -> &'static str {
    match crate::utils::sniff_image_ext(bytes) {
        Some("jpg") => "image/jpeg",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("avif") => "image/avif",
        Some("bmp") => "image/bmp",
        Some("ico") => "image/x-icon",
        _ => "application/octet-stream",
    }
}

async fn read_cached_thumb(dir: &std::path::Path, key: &str) -> Option<(Vec<u8>, &'static str)> {
    for (ext, ct) in [("jpg", "image/jpeg"), ("png", "image/png")] {
        let path = dir.join(format!("{key}.{ext}"));
        if let Ok(bytes) = tokio::fs::read(&path).await
            && !bytes.is_empty()
        {
            return Some((bytes, ct));
        }
    }
    None
}

async fn write_cached_thumb(dir: &std::path::Path, key: &str, ext: &str, bytes: &[u8]) {
    if tokio::fs::create_dir_all(dir).await.is_err() {
        return;
    }
    let tmp = dir.join(format!("{key}.{ext}.tmp-{}", uuid::Uuid::new_v4().simple()));
    let final_path = dir.join(format!("{key}.{ext}"));
    if tokio::fs::write(&tmp, bytes).await.is_ok()
        && tokio::fs::rename(&tmp, &final_path).await.is_err()
    {
        let _ = tokio::fs::remove_file(&tmp).await;
    }
}

fn has_meaningful_alpha(img: &image::DynamicImage) -> bool {
    if !img.color().has_alpha() {
        return false;
    }
    img.to_rgba8().pixels().any(|p| p.0[3] < 250)
}

pub(crate) fn encode_resized(
    bytes: &[u8],
    max_width: u32,
    max_height: u32,
    jpeg_quality: u8,
) -> Option<(Vec<u8>, &'static str, &'static str)> {
    let img = image::load_from_memory(bytes).ok()?;
    let resized = if img.width() > max_width || img.height() > max_height {
        img.resize(max_width, max_height, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    let mut out = Cursor::new(Vec::new());
    if has_meaningful_alpha(&resized) {
        resized.write_to(&mut out, image::ImageFormat::Png).ok()?;
        Some((out.into_inner(), "png", "image/png"))
    } else {
        let rgb = resized.to_rgb8();
        let mut encoder =
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, jpeg_quality);
        encoder.encode_image(&rgb).ok()?;
        Some((out.into_inner(), "jpg", "image/jpeg"))
    }
}

pub(crate) fn encode_thumbnail(bytes: &[u8]) -> Option<(Vec<u8>, &'static str, &'static str)> {
    encode_resized(bytes, MAX_EDGE, MAX_EDGE, JPEG_QUALITY)
}

pub(crate) async fn serve_resized_media(
    state: Arc<AppState>,
    image: &super::Image,
    loc: &storage::Location,
    target_width: u32,
    headers: Option<&HeaderMap>,
) -> Result<Response, sea_orm::DbErr> {
    let base_key = cache_key(loc);
    let variant_key = format!("l3-{base_key}-w{target_width}");
    let etag = format!(
        "W/\"media-{}-w{target_width}\"",
        &image.version[..image.version.len().min(16)]
    );

    if let Some(h) = headers
        && etag_matches(h, &etag)
    {
        return Ok((
            StatusCode::NOT_MODIFIED,
            [
                (
                    header::CACHE_CONTROL,
                    HeaderValue::from_static(IMMUTABLE_CACHE_CONTROL),
                ),
                (
                    header::ETAG,
                    HeaderValue::from_str(&etag)
                        .unwrap_or_else(|_| HeaderValue::from_static("\"media\"")),
                ),
            ],
        )
            .into_response());
    }

    let dir = thumbs_dir();
    if let Some((cached, ct)) = read_cached_thumb(&dir, &variant_key).await {
        return Ok(response_with_headers(
            cached,
            ct,
            &etag,
            IMMUTABLE_CACHE_CONTROL,
        ));
    }

    let _permit = DECODE_SLOTS.acquire().await.map_err(|_| storage::error())?;

    if let Some((cached, ct)) = read_cached_thumb(&dir, &variant_key).await {
        return Ok(response_with_headers(
            cached,
            ct,
            &etag,
            IMMUTABLE_CACHE_CONTROL,
        ));
    }

    let raw = storage::read(&state.db, loc).await?;
    // Skip re-encoding already tiny images or animated GIFs.
    let ext = crate::utils::sniff_image_ext(&raw);
    if raw.len() <= SMALL_PASSTHROUGH_BYTES || ext == Some("gif") {
        let ct = sniff_content_type(&raw);
        return Ok(response_with_headers(
            raw.to_vec(),
            ct,
            &etag,
            "public, max-age=300",
        ));
    }

    let raw_for_encode = raw.clone();
    let encoded = tokio::task::spawn_blocking(move || {
        encode_resized(
            &raw_for_encode,
            target_width,
            target_width.saturating_mul(2),
            MEDIA_RESIZE_JPEG_QUALITY,
        )
    })
    .await
    .ok()
    .flatten();

    if let Some((resized_bytes, out_ext, ct)) = encoded {
        write_cached_thumb(&dir, &variant_key, out_ext, &resized_bytes).await;
        return Ok(response_with_headers(
            resized_bytes,
            ct,
            &etag,
            IMMUTABLE_CACHE_CONTROL,
        ));
    }

    let ct = sniff_content_type(&raw);
    Ok(response_with_headers(
        raw.to_vec(),
        ct,
        &etag,
        "public, max-age=300",
    ))
}

pub async fn serve_thumb(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i32>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let image = super::read(&state.db, 0, id).await?;
        let loc = storage::resolve(&state.db, &image).await?;
        let key = cache_key(&loc);
        let etag = format!("W/\"thumb-{}\"", &key[..16]);

        if etag_matches(&headers, &etag) {
            return Ok::<Response, sea_orm::DbErr>(
                (
                    StatusCode::NOT_MODIFIED,
                    [
                        (
                            header::CACHE_CONTROL,
                            HeaderValue::from_static(IMMUTABLE_CACHE_CONTROL),
                        ),
                        (
                            header::ETAG,
                            HeaderValue::from_str(&etag)
                                .unwrap_or_else(|_| HeaderValue::from_static("\"thumb\"")),
                        ),
                    ],
                )
                    .into_response(),
            );
        }

        let dir = thumbs_dir();
        if let Some((cached, ct)) = read_cached_thumb(&dir, &key).await {
            return Ok(response_with_headers(
                cached,
                ct,
                &etag,
                IMMUTABLE_CACHE_CONTROL,
            ));
        }

        let _permit = DECODE_SLOTS.acquire().await.map_err(|_| storage::error())?;

        if let Some((cached, ct)) = read_cached_thumb(&dir, &key).await {
            return Ok(response_with_headers(
                cached,
                ct,
                &etag,
                IMMUTABLE_CACHE_CONTROL,
            ));
        }

        let raw = storage::read(&state.db, &loc).await?;
        if raw.len() <= SMALL_PASSTHROUGH_BYTES {
            let ct = sniff_content_type(&raw);
            return Ok(response_with_headers(
                raw.to_vec(),
                ct,
                &etag,
                IMMUTABLE_CACHE_CONTROL,
            ));
        }

        let raw_for_encode = raw.clone();
        let encoded = tokio::task::spawn_blocking(move || encode_thumbnail(&raw_for_encode))
            .await
            .ok()
            .flatten();

        if let Some((thumb_bytes, ext, ct)) = encoded
            && thumb_bytes.len() < raw.len()
        {
            write_cached_thumb(&dir, &key, ext, &thumb_bytes).await;
            return Ok(response_with_headers(
                thumb_bytes,
                ct,
                &etag,
                IMMUTABLE_CACHE_CONTROL,
            ));
        }

        let ct = sniff_content_type(&raw);
        Ok(response_with_headers(
            raw.to_vec(),
            ct,
            &etag,
            "public, max-age=300",
        ))
    };

    match tokio::time::timeout(std::time::Duration::from_secs(30), result).await {
        Ok(Ok(response)) => response,
        Ok(Err(_)) => StatusCode::NOT_FOUND.into_response(),
        Err(_) => StatusCode::GATEWAY_TIMEOUT.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba};

    #[test]
    fn thumb_url_appends_short_hex_version() {
        assert_eq!(
            thumb_url(42, "abcdef0123456789abcdef"),
            "/api/public/gallery/thumbs/42?v=abcdef012345"
        );
        assert_eq!(thumb_url(7, ""), "/api/public/gallery/thumbs/7");
    }

    #[test]
    fn opaque_png_encodes_as_resized_jpeg() {
        let img = ImageBuffer::from_fn(800, 600, |x, y| {
            Rgba([(x % 255) as u8, (y % 255) as u8, 128, 255])
        });
        let mut buf = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        let (bytes, ext, ct) = encode_thumbnail(&buf.into_inner()).unwrap();
        assert_eq!(ext, "jpg");
        assert_eq!(ct, "image/jpeg");
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert_eq!(decoded.width(), 400);
        assert_eq!(decoded.height(), 300);
    }

    #[test]
    fn transparent_png_preserves_alpha_as_png() {
        let img = ImageBuffer::from_fn(800, 800, |x, _| {
            Rgba([200, 100, 150, if x < 100 { 0 } else { 255 }])
        });
        let mut buf = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        let (bytes, ext, ct) = encode_thumbnail(&buf.into_inner()).unwrap();
        assert_eq!(ext, "png");
        assert_eq!(ct, "image/png");
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert_eq!(decoded.width(), 400);
        assert_eq!(decoded.height(), 400);
        assert!(decoded.color().has_alpha());
    }

    #[test]
    fn invalid_image_bytes_return_none_without_panic() {
        assert!(encode_thumbnail(b"not-an-image").is_none());
    }

    #[test]
    fn lanczos_media_resize_downscales_wide_cover_and_preserves_small_dimensions() {
        let wide = ImageBuffer::from_fn(1536, 1024, |x, y| {
            Rgba([(x % 255) as u8, (y % 255) as u8, 200, 255])
        });
        let mut buf = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(wide)
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        let (bytes, ext, ct) = encode_resized(&buf.into_inner(), 960, 1920, 88).unwrap();
        assert_eq!(ext, "jpg");
        assert_eq!(ct, "image/jpeg");
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert_eq!(decoded.width(), 960);
        assert_eq!(decoded.height(), 640);

        let small = ImageBuffer::from_fn(320, 180, |_, _| Rgba([100, 120, 140, 255]));
        let mut sbuf = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(small)
            .write_to(&mut sbuf, image::ImageFormat::Png)
            .unwrap();
        let (sbytes, _, _) = encode_resized(&sbuf.into_inner(), 960, 1920, 88).unwrap();
        let sdecoded = image::load_from_memory(&sbytes).unwrap();
        assert_eq!(sdecoded.width(), 320);
        assert_eq!(sdecoded.height(), 180);
    }
}
