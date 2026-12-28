use std::sync::LazyLock;

use serde_json::{Value, json};

use super::app::Reply;

static DOCUMENT: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(&mydns::api::openapi()).unwrap());

fn is_path_of(template: &str, path: &str) -> bool {
    let (template, path) = (template.split('/'), path.split('/'));
    template.clone().count() == path.clone().count()
        && template
            .zip(path)
            .all(|(expected, given)| expected == given || expected.starts_with('{'))
}

fn assert_matches(schema: &Value, value: &Value, context: &str) {
    let mut schema = schema.clone();
    schema["components"] = DOCUMENT["components"].clone();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let errors: Vec<_> = validator
        .iter_errors(value)
        .map(|error| format!("{error} at {}", error.instance_path()))
        .collect();
    assert!(errors.is_empty(), "{context}: {errors:#?}\n{value:#}");
}

/// Fails when an exchange with the server differs from the OpenAPI document.
pub fn check(method: &str, url: &str, body: Option<&str>, reply: &Reply) {
    let path = url.split('?').next().unwrap();
    let mut paths = DOCUMENT["paths"].as_object().unwrap().iter();
    let operation = paths
        .find(|(template, _)| is_path_of(template, path))
        .and_then(|(_, item)| item.get(method.to_lowercase()));
    let Some(operation) = operation else {
        return;
    };
    let context = format!("{method} {url} -> {}", reply.status);

    if let Some(body) = body
        && reply.status < 300
    {
        let schema = &operation["requestBody"]["content"]["application/json"]["schema"];
        assert_matches(schema, &serde_json::from_str(body).unwrap(), &context);
    }

    let responses = &operation["responses"];
    let response = responses
        .get(reply.status.to_string())
        .or_else(|| responses.get("default").filter(|_| reply.status >= 400))
        .unwrap_or_else(|| panic!("{context}: status not documented"));
    let media = reply.headers["content-type"].to_str().unwrap();
    let media = media.split(';').next().unwrap();
    let schema = &response["content"][media]["schema"];
    assert!(!schema.is_null(), "{context}: {media} not documented");
    let value = if media == "application/json" {
        reply.json()
    } else {
        json!(reply.text)
    };
    assert_matches(schema, &value, &context);
}

pub fn check_live_event(event: &Value) {
    let schema = json!({ "$ref": "#/components/schemas/LiveEvent" });
    assert_matches(&schema, event, "live event");
}
