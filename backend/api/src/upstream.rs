//! What the API reads from other services.

/// The whole body, or why not: it passes `max` bytes (by its
/// `Content-Length` or while reading) or the transfer fails.
pub(crate) async fn read_capped(
    mut response: reqwest::Response,
    max: u64,
) -> Result<Vec<u8>, String> {
    let too_large = || "body too large".to_owned();
    if response.content_length().is_some_and(|length| length > max) {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|err| format!("body: {}", err.without_url()))?
    {
        if (bytes.len() + chunk.len()) as u64 > max {
            return Err(too_large());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
