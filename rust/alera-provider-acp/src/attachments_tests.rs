use super::*;
use std::path::PathBuf;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

fn capabilities(image: bool, embedded_context: bool) -> PromptCapabilities {
    PromptCapabilities {
        image,
        embedded_context,
    }
}

fn turn(attachments: Vec<Attachment>) -> TurnInput {
    let mut input = TurnInput::text("thread", "Look.");
    input.attachments = attachments;
    input
}

fn file(path: PathBuf, name: &str) -> Attachment {
    Attachment::File {
        path,
        name: Some(name.into()),
    }
}

#[test]
fn text_decodes_utf8_and_bom_utf16_and_refuses_binary() {
    assert_eq!(decode_text(b"plain").as_deref(), Some("plain"));
    assert_eq!(decode_text(b"\xef\xbb\xbfbom").as_deref(), Some("bom"));
    assert_eq!(decode_text(b"\xff\xfeh\0i\0").as_deref(), Some("hi"));
    assert_eq!(decode_text(b"\xfe\xff\0h\0i").as_deref(), Some("hi"));
    assert_eq!(decode_text(b"\xff\xfeh"), None);
    assert_eq!(decode_text(b"a\0b"), None);
    assert_eq!(decode_text(b"\xc3\x28"), None);
}

#[test]
fn data_urls_take_the_media_type_of_their_bytes() {
    let data = base64::engine::general_purpose::STANDARD.encode(PNG);
    let block = data_url_image(&format!("data:image/jpeg;name=x.jpg;base64,{data}")).unwrap();
    assert_eq!(block["mimeType"], "image/png");
    let unknown = base64::engine::general_purpose::STANDARD.encode(b"not an image at all");
    let block = data_url_image(&format!("data:Image/AVIF;base64,{unknown}")).unwrap();
    assert_eq!(block["mimeType"], "image/avif");
    assert!(data_url_image("https://example.com/a.png").is_err());
    assert!(data_url_image("data:image/png,raw").is_err());
}

#[tokio::test]
async fn attachments_travel_natively_only_where_the_agent_takes_them() {
    let dir = std::env::temp_dir().join(format!("acp-attachments-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let image = dir.join("shot.data");
    std::fs::write(&image, PNG).unwrap();
    let notes = dir.join("u.data");
    std::fs::write(&notes, b"\xff\xfeh\0i\0").unwrap();
    let binary = dir.join("b.data");
    std::fs::write(&binary, b"\0\x01\x02").unwrap();
    let pdf = dir.join("p.data");
    std::fs::write(&pdf, b"%PDF-1.7").unwrap();
    let input = turn(vec![
        Attachment::LocalImage {
            path: image.clone(),
        },
        file(notes.clone(), "notes.txt"),
        file(binary.clone(), "dump.log"),
        file(pdf.clone(), "spec.pdf"),
    ]);

    let plain = prompt_blocks(&input, capabilities(false, false))
        .await
        .unwrap();
    assert_eq!(plain.len(), 1, "only the text, which names every path");
    let text = plain[0]["text"].as_str().unwrap();
    for path in [&image, &notes, &binary, &pdf] {
        assert!(text.contains(&path.display().to_string()));
    }

    let native = prompt_blocks(&input, capabilities(true, true))
        .await
        .unwrap();
    let types = native
        .iter()
        .map(|block| block["type"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(types, ["text", "image", "resource", "resource_link"]);
    assert_eq!(native[1]["mimeType"], "image/png");
    assert_eq!(native[2]["resource"]["text"], "hi");
    assert_eq!(native[3]["name"], "spec.pdf");
    assert!(native[3]["uri"].as_str().unwrap().starts_with("file://"));

    let remote = turn(vec![Attachment::Image {
        url: "data:image/png;base64,AAAA".into(),
    }]);
    assert!(prompt_blocks(&remote, capabilities(false, true))
        .await
        .is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}
