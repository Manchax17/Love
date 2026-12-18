use std::io::Cursor;

use axum::{body::Bytes, http::StatusCode};
use image::{
    DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, codecs::jpeg::JpegEncoder,
};

use crate::error::ApiError;

pub(super) const MAX_BYTES: usize = 8 * 1024 * 1024;

/// The empty IEND chunk: length, type and CRC that close every PNG stream.
const PNG_IEND: [u8; 12] = [
    0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

pub(super) async fn sanitize(bytes: Bytes) -> Result<Vec<u8>, ApiError> {
    tokio::task::spawn_blocking(move || {
        let probe = ImageReader::new(Cursor::new(bytes.clone()))
            .with_guessed_format()
            .map_err(|_| invalid())?;
        let format = probe.format();
        if !matches!(format, Some(ImageFormat::Jpeg | ImageFormat::Png)) {
            return Err(ApiError(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "unsupported_image",
            ));
        }
        // Decoders tolerate a missing terminator; a truncated upload must not
        // be published as if it were complete.
        let terminated = match format {
            Some(ImageFormat::Jpeg) => bytes.windows(2).any(|window| window == [0xff, 0xd9]),
            Some(ImageFormat::Png) => bytes
                .windows(PNG_IEND.len())
                .any(|window| window == PNG_IEND),
            _ => false,
        };
        if !terminated {
            return Err(invalid());
        }
        let mut reader = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|_| invalid())?;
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
