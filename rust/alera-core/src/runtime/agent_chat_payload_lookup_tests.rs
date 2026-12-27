//! The chunk lookup reads a primary key range. These tests compare it with the
//! scan over every item of the chat that it replaced.

use super::super::agent_chat_payloads::{
    chunk_id_range, CHUNK_IDS_SQL, CHUNK_SIZES_SQL, CHUNK_SUMMARY_SQL, CHUNK_TEXTS_SQL,
};
use super::*;

const SCAN_IDS_SQL: &str = "SELECT itemId FROM agentChatItems WHERE chatId = ? AND \
     json_extract(itemJson, '$.type') = 'payload' AND \
     json_type(itemJson, '$.normalized.hidden') = 'true' AND \
     json_extract(itemJson, '$.normalized.payloadOf') = ? ORDER BY seq";

const KEY_RANGE: &str = "itemId >= ? AND itemId < ?";

const PARENTS: &[&str] = &[
    "a",
    "A",
    "aa",
    "a:payload",
    "a:payload:1",
    "a:payload:1:payload:2",
    "a:payload;",
    "a:",
    ":",
    "a%",
    "a_",
    "%",
    "_",
    "a*[b]?",
    "it's",
    "\"quoted\"",
    "back\\slash",
    "with space",
    "turnDiff:turn",
    "é",
    "e\u{301}",
    "日本語:ツール",
    "🧪",
    "\u{10FFFF}",
];

async fn scan_ids(store: &RuntimeStore, chat_id: &str, item_id: &str) -> Vec<String> {
    sqlx::query_scalar(SCAN_IDS_SQL)
        .bind(chat_id)
        .bind(item_id)
        .fetch_all(store.pool())
        .await
        .unwrap()
}

/// Every row `sql` returns, as JSON, with the key range or without it.
async fn rows(
    store: &RuntimeStore,
    sql: &str,
    columns: &str,
    keyed: bool,
    binds: (&str, &str),
) -> Vec<String> {
    let (chat_id, item_id) = binds;
    assert!(sql.contains(KEY_RANGE));
    let inner = if keyed {
        sql.to_string()
    } else {
        sql.replace(KEY_RANGE, "? IS NOT NULL AND ? IS NOT NULL")
    };
    let sql = format!("SELECT json_array({columns}) FROM ({inner})");
    let (from, to) = chunk_id_range(item_id);
    let mut query = sqlx::query_scalar(sqlx::AssertSqlSafe(sql));
    if inner.contains("payloadVersion") {
        query = query.bind(None::<String>).bind(None::<String>);
    }
    query = query.bind(chat_id).bind(from).bind(to).bind(item_id);
    if inner.contains("LIMIT ?") {
        query = query.bind(1_i64).bind(200_i64);
    } else if inner.contains("payloadIndex') < ?") {
        query = query.bind(1_i64).bind(i64::MAX);
    }
    query.fetch_all(store.pool()).await.unwrap()
}

async fn assert_same_as_scan(store: &RuntimeStore, chat_id: &str, item_id: &str) -> Vec<String> {
    let ids = store
        .agent_chat_payload_item_ids(chat_id, item_id)
        .await
        .unwrap();
    assert_eq!(ids, scan_ids(store, chat_id, item_id).await, "{item_id}");
    for (sql, columns) in [
        (CHUNK_IDS_SQL, "itemId"),
        (
            CHUNK_SUMMARY_SQL,
            "total, distinctIndices, firstIndex, lastIndex, invalidRows, maxCursor, firstId",
        ),
        (CHUNK_SIZES_SQL, "byteSize"),
        (CHUNK_TEXTS_SQL, "payloadIndex, text"),
    ] {
        assert_eq!(
            rows(store, sql, columns, true, (chat_id, item_id)).await,
            rows(store, sql, columns, false, (chat_id, item_id)).await,
            "{item_id}: {sql}"
        );
    }
    ids
}

fn chunk_ids(head: &str, indices: impl IntoIterator<Item = usize>) -> Vec<String> {
    indices
        .into_iter()
        .map(|index| format!("{head}:payload:{index}"))
        .collect()
}

#[tokio::test]
async fn key_range_finds_the_same_chunks_as_a_scan_for_every_id_shape() {
    let (_dir, store) = store_with_workspace("ws").await;
    // Each parent id is the start of others, so their key ranges overlap.
    let mut items: Vec<Value> = Vec::new();
    for (n, parent) in PARENTS.iter().enumerate() {
        for index in 1..=2 + n % 3 {
            let chunk = payload_chunk(parent, index, &format!("{n}-{index}"));
            let id = chunk["itemId"].clone();
            items.retain(|item| item["itemId"] != id);
            items.push(chunk);
        }
    }
    // Rows inside the range of `a` that are not chunks of `a`.
    let mut visible = payload_chunk("a", 70, "visible");
    visible["normalized"]["hidden"] = json!(false);
    let mut other_type = payload_chunk("a", 71, "other type");
    other_type["type"] = json!("future_item");
    let mut foreign = payload_chunk("a", 72, "foreign");
    foreign["normalized"]["payloadOf"] = json!("b");
    items.extend([visible, other_type, foreign]);
    let mut half = items.clone();
    half.truncate(items.len() / 2);
    let full = create_items(&store, "full", items, vec![]).await;
    let part = create_items(&store, "part", half, vec![]).await;
    let empty = create_items(&store, "empty", vec![], vec![]).await;
    for parent in PARENTS.iter().chain(&["missing", "a:payload:7"]) {
        assert_same_as_scan(&store, &full, parent).await;
        assert_same_as_scan(&store, &part, parent).await;
        assert!(assert_same_as_scan(&store, &empty, parent).await.is_empty());
    }
    for (n, parent) in PARENTS.iter().enumerate() {
        assert_eq!(
            assert_same_as_scan(&store, &full, parent).await,
            chunk_ids(parent, 1..=2 + n % 3),
        );
    }
    // The one difference: a chunk stored under another head's id, which no
    // version has written, belongs to neither head.
    assert_eq!(scan_ids(&store, &full, "b").await, ["a:payload:72"]);
    assert!(store
        .agent_chat_payload_item_ids(&full, "b")
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn ten_or_more_chunks_keep_commit_order_and_page_order() {
    let (_dir, store) = store_with_workspace("ws").await;
    let order: Vec<usize> = (1..=24)
        .rev()
        .step_by(2)
        .chain((1..=23).step_by(2))
        .collect();
    let mut items = vec![payload_head("head", 24)];
    items.extend(
        order
            .iter()
            .map(|n| payload_chunk("head", *n, &format!("<{n}>"))),
    );
    let chat_id = create_items(&store, "tab", items, vec![]).await;
    assert_eq!(
        assert_same_as_scan(&store, &chat_id, "head").await,
        chunk_ids("head", order)
    );
    let (mut index, mut loaded) = (0, Vec::new());
    loop {
        let page = store
            .agent_chat_payload(&chat_id, "head", index, 7)
            .await
            .unwrap();
        loaded.extend(page.chunks.into_iter().map(|chunk| chunk.text));
        let Some(next) = page.next_index else { break };
        index = next;
    }
    assert_eq!(
        loaded,
        (1..=24).map(|n| format!("<{n}>")).collect::<Vec<_>>()
    );

    let (cursor, next) = next_snapshot(&store, &chat_id).await;
    store
        .commit_agent_chat(
            &chat_id,
            cursor,
            &next,
            &json!({"removedItemIds": ["head:payload:11"]}),
            None,
        )
        .await
        .unwrap();
    assert_eq!(
        assert_same_as_scan(&store, &chat_id, "head").await.len(),
        23
    );
    assert_invalid(
        store
            .agent_chat_payload(&chat_id, "head", 0, 7)
            .await
            .unwrap_err(),
    );
}

#[tokio::test]
async fn rewound_and_forked_turns_keep_only_their_own_chunks() {
    let (_dir, store) = store_with_workspace("ws").await;
    let mut items = Vec::new();
    let mut turns = Vec::new();
    for turn in ["one", "two"] {
        turns.push(json!({"turnId": turn, "status": "completed"}));
        let mut user = item(&format!("user-{turn}"), "user_message", "prompt");
        user["clientMessageId"] = json!(format!("client-{turn}"));
        let head = format!("tool-{turn}");
        for mut value in [
            user,
            payload_head(&head, 2),
            payload_chunk(&head, 1, turn),
            payload_chunk(&head, 2, "tail"),
        ] {
            value["turnId"] = json!(turn);
            items.push(value);
        }
    }
    let chat_id = create_items(&store, "tab", items, turns).await;
    let fork_id = new_chat_id();
    let mut initial = snapshot(&fork_id, "ws", "fork", 0);
    initial["session"] = session("stopped");
    let mut fork = record(&fork_id, "ws", "fork", initial);
    fork.native_thread_id = None;
    store
        .fork_agent_chat_through_turn(
            &chat_id,
            0,
            "one",
            &fork,
            &tab(&fork_id, "ws", "fork"),
            None,
        )
        .await
        .unwrap();
    let (_, mut header) = next_snapshot(&store, &chat_id).await;
    header["turns"] = json!([]);
    header["session"]["status"] = json!("stopped");
    store
        .rewind_agent_chat_before_turn(&chat_id, 0, "two", &header, None)
        .await
        .unwrap();
    for chat in [&chat_id, &fork_id] {
        assert_eq!(
            assert_same_as_scan(&store, chat, "tool-one").await,
            chunk_ids("tool-one", 1..=2)
        );
        assert!(assert_same_as_scan(&store, chat, "tool-two")
            .await
            .is_empty());
        let page = store
            .agent_chat_payload(chat, "tool-one", 0, 200)
            .await
            .unwrap();
        assert_eq!(page.chunks[0].text, "one");
    }
}

#[tokio::test]
async fn chunk_queries_search_the_primary_key_and_never_scan_the_chat() {
    let (_dir, store) = store_with_workspace("ws").await;
    let mut items = vec![payload_head("head", 1), payload_chunk("head", 1, "a")];
    items.extend((0..300).map(|n| item(&format!("item-{n}"), "assistant_message", "Answer")));
    create_items(&store, "tab", items, vec![]).await;
    // The plan has to hold with and without collected statistics.
    for statement in ["SELECT 1", "ANALYZE"] {
        sqlx::query(statement).execute(store.pool()).await.unwrap();
        for sql in [
            CHUNK_IDS_SQL,
            CHUNK_SUMMARY_SQL,
            CHUNK_SIZES_SQL,
            CHUNK_TEXTS_SQL,
        ] {
            let plan = format!("EXPLAIN QUERY PLAN {sql}");
            let mut query = sqlx::query(sqlx::AssertSqlSafe(plan));
            for _ in 0..sql.matches('?').count() {
                query = query.bind("x");
            }
            let details: Vec<String> = query
                .fetch_all(store.pool())
                .await
                .unwrap()
                .iter()
                .map(|row| sqlx::Row::get(row, "detail"))
                .collect();
            let reads: Vec<_> = details
                .iter()
                .filter(|detail| detail.starts_with("SCAN") || detail.starts_with("SEARCH"))
                .collect();
            assert_eq!(
                reads,
                [
                    "SEARCH agentChatItems USING INDEX sqlite_autoindex_agentChatItems_1 \
                  (chatId=? AND itemId>? AND itemId<?)"
                ],
                "{statement}: {sql}"
            );
        }
    }
}

#[tokio::test]
async fn chunk_lookup_never_parses_the_other_items_of_the_chat() {
    let (_dir, store) = store_with_workspace("ws").await;
    let chat_id = create_items(
        &store,
        "tab",
        vec![payload_head("head", 1), payload_chunk("head", 1, "a")],
        vec![],
    )
    .await;
    // SQLite fails as soon as a query parses this row. The index on the same
    // JSON would already refuse to store it.
    sqlx::query("DROP INDEX agentChatItemsClientMessageIdx")
        .execute(store.pool())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO agentChatItems (chatId, itemId, seq, itemJson, byteSize, updatedCursor) \
         VALUES (?, 'other', 100, 'not json', 8, 0)",
    )
    .bind(&chat_id)
    .execute(store.pool())
    .await
    .unwrap();
    assert!(sqlx::query(SCAN_IDS_SQL)
        .bind(&chat_id)
        .bind("head")
        .fetch_all(store.pool())
        .await
        .is_err());
    assert_eq!(
        store
            .agent_chat_payload_item_ids(&chat_id, "head")
            .await
            .unwrap(),
        ["head:payload:1"]
    );
    let page = store
        .agent_chat_payload(&chat_id, "head", 0, 200)
        .await
        .unwrap();
    assert_eq!(page.chunks[0].text, "a");
}
