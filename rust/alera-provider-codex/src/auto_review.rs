//! A command Codex's auto-review denied shows the review's rationale as its
//! output, as T3 Code cce3f8bccb. The review completes before the declined
//! item, so the rationale waits for it by the item it targets.

use crate::provider::CodexProvider;
use serde_json::Value;

impl<T> CodexProvider<T> {
    /// Remembers a denial's rationale, or puts a remembered one on the
    /// declined command it explains when that command printed nothing.
    pub(crate) fn apply_auto_review(&mut self, method: &str, params: &mut Value) {
        match method {
            "item/autoApprovalReview/completed" => {
                let review = params.get("review");
                let denied =
                    review.and_then(|review| review.get("status")?.as_str()) == Some("denied");
                let rationale = review
                    .and_then(|review| review.get("rationale")?.as_str())
                    .map(str::trim)
                    .filter(|rationale| !rationale.is_empty());
                let target = params.get("targetItemId").and_then(Value::as_str);
                if let (true, Some(rationale), Some(target)) = (denied, rationale, target) {
                    self.auto_review_denials.insert(
                        target.to_owned(),
                        format!("Auto-review denied this command: {rationale}"),
                    );
                }
            }
            "item/completed" => {
                let Some(item) = params.get_mut("item").and_then(Value::as_object_mut) else {
                    return;
                };
                if item.get("status").and_then(Value::as_str) != Some("declined") {
                    return;
                }
                let Some(id) = item.get("id").and_then(Value::as_str) else {
                    return;
                };
                let Some(rationale) = self.auto_review_denials.remove(id) else {
                    return;
                };
                let printed = item
                    .get("aggregatedOutput")
                    .and_then(Value::as_str)
                    .is_some_and(|output| !output.is_empty());
                if !printed {
                    item.insert("aggregatedOutput".into(), Value::String(rationale));
                }
            }
            "turn/completed" | "turn/aborted" => self.auto_review_denials.clear(),
            _ => {}
        }
    }
}
