//! Turn attachments as ACP prompt content, after T3 Code's
//! `buildAntigravityPrompt` (`29a33f8827`, `ff8a831067`, `87479a6951`,
//! `9d1f3629b7`). The text names every attachment by its saved path, so the
//! agent can always read it with its own tools; what the agent advertises in
//! `promptCapabilities` also travels natively: images as `image` blocks with
//! the media type their bytes have, text files as embedded `resource`s
//! (UTF-8, or UTF-16 with a byte order mark) and PDFs as `resource_link`s.
//! A file that does not decode as text stays a path.

use crate::AcpProvider;
use agent_client_protocol::AcpProtocolGeneration;
use alera_agent_transport::JsonTransport;
use alera_provider_protocol::{text_with_attachment_paths, Attachment, ProviderError, TurnInput};
use base64::Engine;
use serde_json::{json, Value};
use std::path::Path;

/// T3 Code's per-image limit for provider turns.
const MAX_IMAGE_BYTES: u64 = 10 * 1024 * 1024;
const MAX_TEXT_BYTES: u64 = 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 50 * 1024 * 1024;
const TEXT_EXTENSIONS: &[&str] = &[
    "txt", "md", "markdown", "json", "jsonl", "yaml", "yml", "toml", "xml", "csv", "tsv", "js",
    "jsx", "mjs", "cjs", "ts", "tsx", "html", "css", "scss", "less", "py", "rs", "go", "java",
    "kt", "swift", "c", "h", "cc", "cpp", "hpp", "cs", "rb", "php", "sh", "bash", "zsh", "sql",
    "graphql", "svelte", "vue", "log", "diff", "patch", "ini", "conf", "dart",
];

/// What the agent takes in a prompt beyond text and resource links.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PromptCapabilities {
    pub image: bool,
    pub embedded_context: bool,
}

impl<T: JsonTransport> AcpProvider<T> {
    pub(crate) fn prompt_capabilities(&self) -> PromptCapabilities {
        let Some(initialized) = self.client.initialized() else {
            return PromptCapabilities::default();
        };
        let prefix: &[&str] = match initialized.generation {
            AcpProtocolGeneration::V1 => &["promptCapabilities"],
            _ => &["session", "prompt"],
        };
        let supports = |name: &str| {
            let mut path = prefix.to_vec();
            path.push(name);
            initialized.capabilities.supports(&path)
        };
        PromptCapabilities {
            image: supports("image"),
            embedded_context: supports("embeddedContext"),
        }
    }
}

/// The prompt of `input`: its text with the attachments' paths, then the
/// attachments the agent takes natively.
pub(crate) async fn prompt_blocks(
    input: &TurnInput,
    capabilities: PromptCapabilities,
) -> Result<Vec<Value>, ProviderError> {
    let text = text_with_attachment_paths(&input.input, &input.attachments);
    let mut blocks = vec![json!({"type": "text", "text": text})];
    let mut total = 0u64;
    for attachment in &input.attachments {
        let block = match attachment {
            Attachment::Image { url } => {
                if !capabilities.image {
                    return Err(ProviderError::Unsupported(
                        "This agent does not accept images.".into(),
                    ));
                }
                Some(data_url_image(url)?)
            }
            Attachment::LocalImage { path } if capabilities.image => {
                local_image(path, &mut total).await
            }
            Attachment::File { path, name } if capabilities.embedded_context => {
                local_file(path, name.as_deref(), &mut total).await
            }
            _ => None,
        };
        blocks.extend(block);
    }
    Ok(blocks)
}

async fn read_bounded(path: &Path, limit: u64, total: &mut u64) -> Option<Vec<u8>> {
    let metadata = tokio::fs::metadata(path).await.ok()?;
    if !metadata.is_file() || metadata.len() > limit || *total + metadata.len() > MAX_TOTAL_BYTES {
        return None;
    }
    let bytes = tokio::fs::read(path).await.ok()?;
    let size = bytes.len() as u64;
    // The file may have grown since its metadata was read.
    if size > limit || *total + size > MAX_TOTAL_BYTES {
        return None;
    }
    *total += size;
    Some(bytes)
}

async fn local_image(path: &Path, total: &mut u64) -> Option<Value> {
    let bytes = read_bounded(path, MAX_IMAGE_BYTES, total).await?;
    let mime = image_mime(&bytes)?;
    let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Some(json!({"type": "image", "data": data, "mimeType": mime}))
}

async fn local_file(path: &Path, name: Option<&str>, total: &mut u64) -> Option<Value> {
    let label = name.filter(|name| !name.trim().is_empty());
    let extension = label
        .and_then(|name| Path::new(name).extension())
        .or_else(|| path.extension())
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    let uri = url::Url::from_file_path(path).ok()?.to_string();
    let display = label
        .map(str::to_owned)
        .or_else(|| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "Attachment".into());
    if extension.as_deref() == Some("pdf") {
        let metadata = tokio::fs::metadata(path).await.ok()?;
        if !metadata.is_file() {
            return None;
        }
        return Some(json!({
            "type": "resource_link",
            "uri": uri,
            "name": display,
            "mimeType": "application/pdf",
            "size": metadata.len(),
        }));
    }
    if !extension.is_some_and(|extension| TEXT_EXTENSIONS.contains(&extension.as_str())) {
        return None;
    }
    let bytes = read_bounded(path, MAX_TEXT_BYTES, total).await?;
    let Some(text) = decode_text(&bytes) else {
        *total -= bytes.len() as u64;
        return None;
    };
    Some(json!({
        "type": "resource",
        "resource": {"uri": uri, "mimeType": "text/plain", "text": text},
    }))
}

/// UTF-8, or UTF-16 with a byte order mark. Other encodings and binary data
/// stay paths, so the agent reads them with its own tools.
pub(crate) fn decode_text(bytes: &[u8]) -> Option<String> {
    let text = match bytes {
        [0xff, 0xfe, rest @ ..] => utf16(rest, u16::from_le_bytes)?,
        [0xfe, 0xff, rest @ ..] => utf16(rest, u16::from_be_bytes)?,
        [0xef, 0xbb, 0xbf, rest @ ..] => std::str::from_utf8(rest).ok()?.to_owned(),
        _ => std::str::from_utf8(bytes).ok()?.to_owned(),
    };
    (!text.contains('\0')).then_some(text)
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> Option<String> {
    let (pairs, rest) = bytes.as_chunks::<2>();
    if !rest.is_empty() {
        return None;
    }
    let units = pairs.iter().map(|pair| unit(*pair)).collect::<Vec<_>>();
    String::from_utf16(&units).ok()
}

/// The formats T3 Code sends to providers as images, read from the bytes.
pub(crate) fn image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// A base64 data URL image. Its media type comes from the bytes when they
/// name one, else from the URL without its parameters.
fn data_url_image(url: &str) -> Result<Value, ProviderError> {
    let invalid = || ProviderError::Validation("The image attachment is not a data URL.".into());
    let (header, data) = url
        .strip_prefix("data:")
        .and_then(|rest| rest.split_once(','))
        .ok_or_else(invalid)?;
    let mut parts = header.split(';').map(str::trim);
    let declared = parts.next().unwrap_or_default().to_ascii_lowercase();
    if !parts.any(|part| part.eq_ignore_ascii_case("base64")) {
        return Err(invalid());
    }
    let head = &data[..data.len().min(24) / 4 * 4];
    let sniffed = base64::engine::general_purpose::STANDARD
        .decode(head)
        .ok()
        .and_then(|bytes| image_mime(&bytes));
    let mime = sniffed.map(str::to_owned).unwrap_or(declared);
    if !mime.starts_with("image/") {
        return Err(invalid());
    }
    Ok(json!({"type": "image", "data": data, "mimeType": mime}))
}

#[cfg(test)]
#[path = "attachments_tests.rs"]
mod tests;
