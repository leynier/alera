//! ACP plans as the chat's plan steps, after T3 Code `bbda0c1071` and
//! `5ff1482765`. A legacy `plan` replaces the turn's plan; ACP v2's
//! `plan_update` names its plan, so a later update replaces that plan's steps
//! across turns and `plan_removed` drops it. A cancelled step is not
//! outstanding work, so it is left out rather than shown as pending.

use crate::AcpProvider;
use alera_agent_transport::JsonTransport;
use alera_provider_protocol::{EventKind, ProviderEvent};
use serde_json::{json, Value};

/// Identified plans a session keeps at once; older ones are dropped.
const MAX_PLANS: usize = 32;
const LEGACY_PLAN: &str = "legacy";

#[derive(Debug, Clone)]
struct Plan {
    id: String,
    payload: Value,
}

#[derive(Debug, Default)]
pub(crate) struct AcpPlans {
    /// Live plans, the most recently updated last.
    plans: Vec<Plan>,
    /// The plan the running turn shows, if it showed one.
    shown: Option<String>,
}

impl AcpPlans {
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    /// A new turn shows no plan until one is updated; the legacy plan
    /// belongs to the turn that sent it.
    pub(crate) fn turn_started(&mut self) {
        self.shown = None;
        self.plans.retain(|plan| plan.id != LEGACY_PLAN);
    }

    /// The plan payload `update` leaves the turn showing, or `None` when it
    /// changes nothing the turn shows.
    fn apply(&mut self, update: &Value) -> Option<Value> {
        match update.get("sessionUpdate").and_then(Value::as_str) {
            Some("plan") => {
                let payload = steps_payload(update.get("entries"), None);
                Some(self.upsert(LEGACY_PLAN.into(), payload))
            }
            Some("plan_update") => {
                let plan = update.get("plan")?;
                let id = plan_id(plan.get("planId").or_else(|| plan.get("id")))?;
                let payload = match plan.get("type").and_then(Value::as_str) {
                    Some("markdown") => text_payload(plan.get("content")?.as_str()?),
                    Some("file") => text_payload(plan.get("uri")?.as_str()?),
                    Some("items") | None => steps_payload(plan.get("entries"), Some(&id)),
                    Some(_) => return None,
                };
                Some(self.upsert(id, payload))
            }
            Some("plan_removed") => {
                let id = plan_id(update.get("planId"))?;
                let position = self.plans.iter().position(|plan| plan.id == id)?;
                self.plans.remove(position);
                if self.shown.as_deref() != Some(id.as_str()) {
                    return None;
                }
                let next = self.plans.last().cloned();
                self.shown = next.as_ref().map(|plan| plan.id.clone());
                Some(next.map_or_else(|| json!({"plan": []}), |plan| plan.payload))
            }
            _ => None,
        }
    }

    fn upsert(&mut self, id: String, payload: Value) -> Value {
        self.plans.retain(|plan| plan.id != id);
        if self.plans.len() >= MAX_PLANS {
            self.plans.remove(0);
        }
        self.plans.push(Plan {
            id: id.clone(),
            payload: payload.clone(),
        });
        self.shown = Some(id);
        payload
    }
}

fn plan_id(value: Option<&Value>) -> Option<String> {
    let id = value?.as_str()?.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

fn steps_payload(entries: Option<&Value>, plan_id: Option<&str>) -> Value {
    let steps = entries
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            let status = match entry.get("status").and_then(Value::as_str) {
                Some("cancelled" | "canceled") => return None,
                Some("completed") => "completed",
                Some("in_progress" | "inProgress") => "inProgress",
                _ => "pending",
            };
            let text = entry
                .get("content")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map_or_else(|| format!("Step {}", index + 1), str::to_owned);
            Some(json!({"step": text, "status": status}))
        })
        .collect::<Vec<_>>();
    let mut payload = json!({"plan": steps});
    if let Some(id) = plan_id {
        payload["planId"] = Value::from(id);
    }
    payload
}

fn text_payload(text: &str) -> Value {
    json!({"plan": [], "text": text})
}

impl<T: JsonTransport> AcpProvider<T> {
    /// Turns a mapped plan update into the steps its turn shows.
    pub(crate) fn settle_plan(&mut self, event: &mut ProviderEvent) {
        if event.kind != EventKind::TurnPlanUpdated {
            return;
        }
        let update = event.payload.get("plan").cloned().unwrap_or(Value::Null);
        match self.plans.apply(&update) {
            Some(payload) if event.turn_id.is_some() => event.payload = payload,
            _ => {
                event.kind = EventKind::Unknown("acp.session-update.plan".into());
                event.payload = update;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::AcpPlans;
    use serde_json::json;

    #[test]
    fn identified_plans_replace_and_remove_and_cancelled_steps_drop() {
        let mut plans = AcpPlans::default();
        let a = plans
            .apply(&json!({"sessionUpdate":"plan_update","plan":{"type":"items","planId":"a","entries":[
                {"content":"Write the fix","status":"completed"},
                {"content":"Try another approach","status":"cancelled"},
                {"content":" ","status":"in_progress"},
            ]}}))
            .unwrap();
        assert_eq!(
            a,
            json!({"planId":"a","plan":[
                {"step":"Write the fix","status":"completed"},
                {"step":"Step 3","status":"inProgress"},
            ]})
        );
        plans.turn_started();
        let b = plans
            .apply(&json!({"sessionUpdate":"plan_update","plan":{"type":"markdown","planId":"b","content":"# Plan"}}))
            .unwrap();
        assert_eq!(b, json!({"plan":[],"text":"# Plan"}));
        let after_b = plans
            .apply(&json!({"sessionUpdate":"plan_removed","planId":"b"}))
            .unwrap();
        assert_eq!(after_b["planId"], "a", "the remaining plan shows again");
        plans.turn_started();
        assert!(plans
            .apply(&json!({"sessionUpdate":"plan_removed","planId":"a"}))
            .is_none());
        assert!(plans
            .apply(&json!({"sessionUpdate":"plan_removed","planId":"missing"}))
            .is_none());
    }

    #[test]
    fn legacy_plans_belong_to_their_turn() {
        let mut plans = AcpPlans::default();
        let legacy = plans
            .apply(
                &json!({"sessionUpdate":"plan","entries":[{"content":"Read","status":"pending"}]}),
            )
            .unwrap();
        assert_eq!(legacy, json!({"plan":[{"step":"Read","status":"pending"}]}));
        plans.turn_started();
        assert!(plans.plans.is_empty());
    }
}
