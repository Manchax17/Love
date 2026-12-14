use std::io::Cursor;

use axum::{body::Bytes, http::StatusCode};
use image::{
    DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, codecs::jpeg::JpegEncoder,
};

use crate::error::ApiError;

pub(super) const MAX_BYTES: usize = 8 * 1024 * 1024;

pub(super) async fn sanitize(bytes: Bytes) -> Result<Vec<u8>, ApiError> {
    tokio::task::spawn_blocking(move || {
        let mut reader = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|_| invalid())?;
        if !matches!(reader.format(), Some(ImageFormat::Jpeg | ImageFormat::Png)) {
            return Err(ApiError(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "unsupported_image",
            ));
        }
        let mut limits = Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(64 * 1024 * 1024);
        reader.limits(limits);
        let mut decoder = reader.into_decoder().map_err(|_| invalid())?;
        let orientation = decoder.orientation().map_err(|_| invalid())?;
        let mut image = DynamicImage::from_decoder(decoder).map_err(|_| invalid())?;
        image.apply_orientation(orientation);
        if image.width() > 1920 || image.height() > 1920 {
            image = image.thumbnail(1920, 1920);
        }
        let rgb = image.into_rgb8();
        let mut output = Vec::new();
        JpegEncoder::new_with_quality(&mut output, 86)
            .encode(
                &rgb,
                rgb.width(),
                rgb.height(),
                image::ExtendedColorType::Rgb8,
            )
            .map_err(|_| ApiError::internal())?;
        if output.len() > MAX_BYTES {
            return Err(invalid());
        }
        Ok(output)
    })
    .await
    .map_err(|_| ApiError::internal())?
}

fn invalid() -> ApiError {
    ApiError(StatusCode::UNPROCESSABLE_ENTITY, "invalid_image")
}
