//! The comment part of a chat pull request watch step: new comments by
//! anyone but the pull request's author wake the chat, except CodeRabbit's
//! "Review triggered" acknowledgements (T3 Code's `isReviewAcknowledgement`).

use serde_json::{json, Value};

use super::chat_pull_request_checks::list;

const BODY_LIMIT: usize = 200;
const ACKNOWLEDGEMENT_SCAN: usize = 1_000;

pub(crate) fn comments(review: &Value) -> Vec<&Value> {
    review["comments"]
        .as_array()
        .into_iter()
        .flatten()
        .collect()
}

pub(crate) fn comment_id(comment: &Value) -> String {
    match &comment["id"] {
        Value::String(id) if !id.is_empty() => id.clone(),
        Value::Number(id) if id.as_i64() != Some(0) => id.to_string(),
        _ => format!(
            "{}:{}:{}",
            comment["threadId"].as_str().unwrap_or(""),
            comment["author"].as_str().unwrap_or(""),
            comment["body"].as_str().unwrap_or("")
        ),
    }
}

pub(crate) fn seen_comments(state: &Value) -> Vec<String> {
    state["seenComments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_str().map(str::to_owned))
        .collect()
}

/// Marks every comment of `review` seen and returns the block for the new
/// ones that should wake the chat.
pub(crate) fn fresh_remarks(state: &mut Value, review: &Value) -> Option<String> {
    let author = review["author"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let mut seen = seen_comments(state);
    let mut fresh = Vec::new();
    for comment in comments(review) {
        let id = comment_id(comment);
        if seen.contains(&id) {
            continue;
        }
        seen.push(id);
        let login = comment["author"].as_str().unwrap_or("").trim();
        if !author.is_empty() && login.to_lowercase() == author {
            continue;
        }
        if is_review_acknowledgement(comment) {
            continue;
        }
        fresh.push(remark_line(comment));
    }
    state["seenComments"] = json!(seen);
    if fresh.is_empty() {
        return None;
    }
    let noun = if fresh.len() == 1 {
        "comment"
    } else {
        "comments"
    };
    Some(format!("- {} new {noun}:\n{}", fresh.len(), list(fresh)))
}

/// CodeRabbit's auto-reply to "@coderabbitai review": "Actions performed
/// ... Review triggered." It asks nothing of the agent.
pub(crate) fn is_review_acknowledgement(comment: &Value) -> bool {
    let login = comment["author"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_lowercase();
    if login.strip_suffix("[bot]").unwrap_or(&login) != "coderabbitai" {
        return false;
    }
    let body: String = comment["body"]
        .as_str()
        .unwrap_or("")
        .chars()
        .take(ACKNOWLEDGEMENT_SCAN)
        .collect();
    let Some(marker) = body.find("<!-- This is an auto-generated reply by CodeRabbit -->") else {
        return false;
    };
    let rest = &body[marker..];
    let Some(summary) = ["Actions performed</summary>", "Action performed</summary>"]
        .iter()
        .find_map(|text| rest.find(text).map(|at| at + text.len()))
    else {
        return false;
    };
    let after = rest[summary..]
        .replace("<dl>", "")
        .replace("<dd>", "")
        .replace("<br>", "");
    let after = after.trim_start();
    after.starts_with("Review triggered.") || after.starts_with("Full review triggered.")
}

fn remark_line(comment: &Value) -> String {
    let login = comment["author"]
        .as_str()
        .filter(|login| !login.trim().is_empty())
        .unwrap_or("someone");
    let path = comment["path"]
        .as_str()
        .filter(|path| !path.is_empty())
        .map(|path| format!(" on {path}"))
        .unwrap_or_default();
    let body = clean_body(comment["body"].as_str().unwrap_or(""));
    let said = if body.is_empty() {
        comment["state"]
            .as_str()
            .filter(|state| !state.is_empty())
            .unwrap_or("reviewed")
            .to_owned()
    } else {
        format!("\"{body}\"")
    };
    let link = comment["url"]
        .as_str()
        .filter(|url| !url.is_empty())
        .map(|url| format!(" {url}"))
        .unwrap_or_default();
    format!("  - {login}{path}: {said}{link}")
}

/// HTML comments removed, whitespace collapsed, cut to 200 characters.
fn clean_body(body: &str) -> String {
    let mut text = String::new();
    let mut rest = body;
    while let Some(start) = rest.find("<!--") {
        text.push_str(&rest[..start]);
        rest = rest[start..]
            .find("-->")
            .map(|end| &rest[start + end + 3..])
            .unwrap_or("");
    }
    text.push_str(rest);
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= BODY_LIMIT {
        return text;
    }
    format!(
        "{}...",
        text.chars().take(BODY_LIMIT - 3).collect::<String>()
    )
}
