//! Prompt attachments and the images saved with a message.
//! Moved out of `main.rs` on 29 November 2026 with no logic change.

use super::*;

pub(crate) const MAX_PROMPT_ATTACHMENTS: usize = 8;
pub(crate) const MAX_ATTACHMENT_BYTES: u64 = 10 * 1024 * 1024;

/// Accepts staged local image paths. Media type comes from the file
/// signature, never from the caller, and every file is checked again here.
pub(crate) fn prompt_attachments(value: &Value) -> Result<Vec<PromptAttachment>, DispatchError> {
    let invalid = |message: &str| derr("invalid_argument", message, StatusCode::BAD_REQUEST);
    let items = match value {
        Value::Null => return Ok(Vec::new()),
        Value::Array(items) => items,
        _ => return Err(invalid("attachments must be an array")),
    };
    if items.len() > MAX_PROMPT_ATTACHMENTS { return Err(invalid("A message can include up to 8 images.")); }
    items.iter().map(|item| {
        let path = item["path"].as_str().filter(|path| !path.is_empty()).map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or_else(|| invalid("Each attachment needs an absolute file path."))?;
        let metadata = std::fs::metadata(&path).map_err(|_| invalid("An attached image is no longer available."))?;
        if !metadata.is_file() || metadata.len() == 0 { return Err(invalid("An attachment is not a readable image file.")); }
        if metadata.len() > MAX_ATTACHMENT_BYTES { return Err(invalid("Images must be 10 MB or smaller.")); }
        let mut header = [0u8; 12];
        let read = std::fs::File::open(&path).and_then(|mut file| { use std::io::Read; file.read(&mut header) }).unwrap_or(0);
        let media_type = image_media_type(&header[..read]).ok_or_else(|| invalid("Only PNG, JPEG, GIF and WebP images can be attached."))?;
        let fallback = path.file_name().and_then(|name| name.to_str()).unwrap_or("image").to_owned();
        let name = item["name"].as_str().unwrap_or(&fallback).chars().filter(|c| !c.is_control()).take(120).collect::<String>();
        Ok(PromptAttachment { path, name: if name.trim().is_empty() { fallback } else { name }, media_type: media_type.into() })
    }).collect()
}

/// The image type from its first bytes. Shared with the generated-image path,
/// which has to check what a provider handed it before it is kept.
pub(crate) fn image_media_type(header: &[u8]) -> Option<&'static str> {
    if header.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) { return Some("image/png"); }
    if header.starts_with(&[0xFF, 0xD8, 0xFF]) { return Some("image/jpeg"); }
    if header.starts_with(b"GIF87a") || header.starts_with(b"GIF89a") { return Some("image/gif"); }
    if header.len() >= 12 && &header[..4] == b"RIFF" && &header[8..12] == b"WEBP" { return Some("image/webp"); }
    None
}

/// Sent images are copied into the daemon's own folder when the prompt is
/// accepted, so the thumbnail in the transcript survives the staging folder's
/// clean-up, a reload and a restart. The file name is recorded on the message
/// and is the only thing a thumbnail read accepts.
pub(crate) const MESSAGE_IMAGE_DIR: &str = "message-images";

pub(crate) fn message_images_dir(st: &AppState) -> Result<PathBuf, DispatchError> {
    let base = st.team.data_dir.lock().ok().and_then(|dir| dir.clone());
    base.map(|dir| dir.join(MESSAGE_IMAGE_DIR)).ok_or_else(|| derr("unavailable", "The image folder is unavailable.", StatusCode::SERVICE_UNAVAILABLE))
}

pub(crate) fn attachment_extension_for(media_type: &str) -> &'static str {
    match media_type { "image/png" => "png", "image/jpeg" => "jpg", "image/gif" => "gif", _ => "webp" }
}

/// Copies every accepted attachment into the daemon's folder and returns the
/// stored file names in attachment order. A failed copy leaves that attachment
/// on its staged path, so the message still reaches the provider.
pub(crate) fn persist_message_images(st: &AppState, turn: &str, attachments: &[PromptAttachment]) -> Vec<Option<String>> {
    if attachments.is_empty() { return Vec::new(); }
    let Ok(dir) = message_images_dir(st) else { return attachments.iter().map(|_| None).collect() };
    if std::fs::create_dir_all(&dir).is_err() { return attachments.iter().map(|_| None).collect() }
    attachments.iter().enumerate().map(|(index, attachment)| {
        let file = format!("{turn}-{index}.{}", attachment_extension_for(&attachment.media_type));
        std::fs::copy(&attachment.path, dir.join(&file)).ok().map(|_| file)
    }).collect()
}

/// Removes the copies made for a message that was not taken after all.
pub(crate) fn discard_message_images(st: &AppState, stored: &[Option<String>]) {
    let Ok(dir) = message_images_dir(st) else { return };
    for file in stored.iter().flatten() { let _ = std::fs::remove_file(dir.join(file)); }
}

/// `message.image`: one image of one message as a data URL. The message must
/// belong to the conversation, and the image is read from what that message
/// recorded (a daemon-owned file, or the staged path an older message saved),
/// never from a path the caller supplies.
pub(crate) fn message_image(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let session_id = p["sessionId"].as_str().filter(|value| !value.is_empty())
        .ok_or_else(|| derr("invalid_argument", "sessionId is required", StatusCode::BAD_REQUEST))?;
    let message_id = p["messageId"].as_str().filter(|value| !value.is_empty() && value.len() <= 128)
        .ok_or_else(|| derr("invalid_argument", "messageId is invalid", StatusCode::BAD_REQUEST))?;
    let index = p["index"].as_u64().filter(|index| *index < MAX_PROMPT_ATTACHMENTS as u64)
        .ok_or_else(|| derr("invalid_argument", "index must be the position of an image in this message", StatusCode::BAD_REQUEST))? as usize;
    let _session = st.db.session_detail(session_id).map_err(|_| derr("not_found", "Conversation not found.", StatusCode::NOT_FOUND))?;
    let attachments = st.db.message_attachments(session_id, message_id)
        .map_err(|_| derr("not_found", "That image is not part of this conversation.", StatusCode::NOT_FOUND))?;
    let attachment = attachments.get(index).ok_or_else(|| derr("not_found", "That image is not part of this message.", StatusCode::NOT_FOUND))?;
    let stored = attachment["file"].as_str().filter(|file| !file.is_empty());
    let path = match stored {
        Some(file) => {
            // A recorded file is a bare name inside the daemon's folder.
            if file.contains('/') || file.contains('\\') || file.contains("..") {
                return Err(derr("not_found", "That image is not available.", StatusCode::NOT_FOUND));
            }
            message_images_dir(st)?.join(file)
        }
        // An older message kept only its staged path; it is still the path that
        // message recorded, and the signature is checked again below.
        None => PathBuf::from(attachment["path"].as_str().filter(|path| !path.is_empty())
            .ok_or_else(|| derr("not_found", "That image is no longer available.", StatusCode::NOT_FOUND))?),
    };
    let metadata = std::fs::metadata(&path).map_err(|_| derr("not_found", "The image file is no longer available.", StatusCode::NOT_FOUND))?;
    if !metadata.is_file() || metadata.len() == 0 { return Err(derr("not_found", "The image file is no longer available.", StatusCode::NOT_FOUND)); }
    if metadata.len() > MAX_ATTACHMENT_BYTES { return Err(derr("not_found", "The image file is too large to show.", StatusCode::NOT_FOUND)); }
    let bytes = std::fs::read(&path).map_err(|_| derr("not_found", "The image file is no longer available.", StatusCode::NOT_FOUND))?;
    let media_type = image_media_type(&bytes[..bytes.len().min(12)])
        .ok_or_else(|| derr("not_found", "The saved image is damaged.", StatusCode::NOT_FOUND))?;
    Ok(json!({
        "messageId": message_id,
        "index": index,
        "name": attachment["name"],
        "mediaType": media_type,
        "dataUrl": format!("data:{media_type};base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)),
    }))
}
