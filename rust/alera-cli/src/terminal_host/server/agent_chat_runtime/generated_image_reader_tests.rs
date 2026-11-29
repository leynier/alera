use super::*;

#[test]
fn only_an_item_that_generated_or_viewed_an_image_names_a_file() {
    let item = json!({
        "type": "image_generation",
        "normalized": {"imagePath": "/codex/a.png"},
        "data": {"savedPath": "/codex/b.png"},
    });
    assert_eq!(generated_image_path(&item).unwrap(), "/codex/a.png");
    let saved = json!({"type": "image_generation", "data": {"savedPath": "/codex/b.png"}});
    assert_eq!(generated_image_path(&saved).unwrap(), "/codex/b.png");
    let viewed = json!({"type": "image_view", "normalized": {"imagePath": "/x.png"}});
    assert_eq!(generated_image_path(&viewed).unwrap(), "/x.png");
    let code = |item: Value| generated_image_path(&item).unwrap_err().to_string();
    // A tool's own data never names the file; only the derived path does.
    assert!(code(json!({
        "type": "dynamic_tool_call",
        "data": {"savedPath": "/x.png"},
        "normalized": {"toolName": "Read"},
    }))
    .contains("shows no image"));
    assert!(code(json!({"type": "image_generation", "data": {}})).contains("no saved file"));
}
