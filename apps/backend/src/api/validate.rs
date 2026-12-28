use std::{collections::BTreeMap, str::FromStr};

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Map, Value, json};

#[derive(Debug, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FieldErrors {
    form_errors: Vec<String>,
    field_errors: BTreeMap<&'static str, Vec<String>>,
}

impl FieldErrors {
    pub fn of(name: &'static str, message: &str) -> Self {
        Self {
            field_errors: BTreeMap::from([(name, vec![message.into()])]),
            ..Self::default()
        }
    }
}

pub struct Fields<'a> {
    object: &'a Map<String, Value>,
    errors: FieldErrors,
    properties: Map<String, Value>,
    required: Vec<&'static str>,
}

type Checked<T> = Result<T, Vec<String>>;
type Run<T> = Box<dyn Fn(&Value) -> Checked<T>>;

/// A check and the JSON schema of the values it accepts.
pub struct Check<T> {
    schema: Value,
    run: Run<T>,
}

impl<T> Check<T> {
    fn new(schema: Value, run: impl Fn(&Value) -> Checked<T> + 'static) -> Self {
        Self {
            schema,
            run: Box::new(run),
        }
    }
}

impl<'a> Fields<'a> {
    pub fn new(body: &'a Value) -> Result<Self, FieldErrors> {
        match body {
            Value::Object(object) => Ok(Self::of(object)),
            other => Err(FieldErrors {
                form_errors: unexpected("object", other),
                ..FieldErrors::default()
            }),
        }
    }

    fn of(object: &'a Map<String, Value>) -> Self {
        Self {
            object,
            errors: FieldErrors::default(),
            properties: Map::new(),
            required: Vec::new(),
        }
    }

    /// The schema of the bodies that `read` accepts: every field it asks for.
    pub fn schema<T>(read: impl FnOnce(&mut Fields) -> Option<T>) -> Value {
        let nothing = Map::new();
        let mut fields = Fields::of(&nothing);
        read(&mut fields);
        json!({
            "type": "object",
            "properties": fields.properties,
            "required": fields.required,
        })
    }

    pub fn optional<T>(&mut self, name: &'static str, check: Check<T>) -> Option<T> {
        self.properties.insert(name.into(), check.schema);
        match (check.run)(self.object.get(name)?) {
            Ok(value) => Some(value),
            Err(messages) => {
                self.push(name, messages);
                None
            }
        }
    }

    pub fn nullable<T: 'static>(
        &mut self,
        name: &'static str,
        mut check: Check<T>,
    ) -> Option<Option<T>> {
        check.schema["type"] = json!([check.schema["type"], "null"]);
        let nullable = Check::new(check.schema, move |value| match value {
            Value::Null => Ok(None),
            value => (check.run)(value).map(Some),
        });
        self.optional(name, nullable)
    }

    pub fn required<T>(&mut self, name: &'static str, check: Check<T>) -> Option<T> {
        self.required.push(name);
        if !self.object.contains_key(name) {
            self.push(name, vec!["Required".into()]);
        }
        self.optional(name, check)
    }

    fn push(&mut self, name: &'static str, messages: Vec<String>) {
        let errors = self.errors.field_errors.entry(name).or_default();
        errors.extend(messages);
    }

    pub fn finish<T>(self, value: Option<T>) -> Result<T, FieldErrors> {
        match value {
            Some(value) if self.errors.field_errors.is_empty() => Ok(value),
            _ => Err(self.errors),
        }
    }
}

fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn unexpected(expected: &str, received: &Value) -> Vec<String> {
    let received = type_name(received);
    vec![format!("Expected {expected}, received {received}")]
}

fn read_text(value: &Value, min: usize, max: usize) -> Checked<String> {
    let Value::String(text) = value else {
        return Err(unexpected("string", value));
    };
    let len = text.encode_utf16().count();
    if len < min {
        return Err(vec![format!(
            "String must contain at least {min} character(s)"
        )]);
    }
    if len > max {
        return Err(vec![format!(
            "String must contain at most {max} character(s)"
        )]);
    }
    Ok(text.clone())
}

fn text_schema(min: usize, max: usize) -> Value {
    let mut schema = json!({ "type": "string" });
    if min > 0 {
        schema["minLength"] = min.into();
    }
    if max < usize::MAX {
        schema["maxLength"] = max.into();
    }
    schema
}

pub fn text(min: usize, max: usize) -> Check<String> {
    Check::new(text_schema(min, max), move |value| {
        read_text(value, min, max)
    })
}

pub fn url(max: usize) -> Check<String> {
    let mut schema = text_schema(0, max);
    schema["format"] = "uri".into();
    Check::new(schema, move |value| {
        let text = read_text(value, 0, max)?;
        match url::Url::parse(&text) {
            Ok(_) => Ok(text),
            Err(_) => Err(vec!["Invalid url".into()]),
        }
    })
}

pub fn boolean() -> Check<bool> {
    Check::new(json!({ "type": "boolean" }), |value| {
        value.as_bool().ok_or_else(|| unexpected("boolean", value))
    })
}

pub fn integer(min: i64, max: i64) -> Check<i64> {
    let mut schema = json!({ "type": "integer", "format": "int64" });
    if min > -i64::MAX {
        schema["minimum"] = min.into();
    }
    if max < i64::MAX {
        schema["maximum"] = max.into();
    }
    Check::new(schema, move |value| {
        let Some(number) = value.as_f64() else {
            return Err(unexpected("number", value));
        };
        let whole = value.as_i64().unwrap_or(number as i64);
        let mut errors = Vec::new();
        if number.fract() != 0.0 {
            errors.push("Expected integer, received float".into());
        }
        if number < min as f64 {
            errors.push(format!("Number must be greater than or equal to {min}"));
        }
        if number > max as f64 {
            errors.push(format!("Number must be less than or equal to {max}"));
        }
        if errors.is_empty() {
            Ok(whole)
        } else {
            Err(errors)
        }
    })
}

pub fn texts(min: usize, max_len: usize) -> Check<Vec<String>> {
    let mut schema = json!({ "type": "array", "items": text_schema(0, max_len) });
    if min > 0 {
        schema["minItems"] = min.into();
    }
    Check::new(schema, move |value| {
        let Value::Array(items) = value else {
            return Err(unexpected("array", value));
        };
        if items.len() < min {
            return Err(vec![format!(
                "Array must contain at least {min} element(s)"
            )]);
        }
        let mut valid = Vec::with_capacity(items.len());
        let mut errors = Vec::new();
        for item in items {
            match read_text(item, 0, max_len) {
                Ok(item) => valid.push(item),
                Err(messages) => errors.extend(messages),
            }
        }
        if errors.is_empty() {
            Ok(valid)
        } else {
            Err(errors)
        }
    })
}

pub fn one_of<T: FromStr>(values: &'static [&'static str]) -> Check<T> {
    Check::new(json!({ "type": "string", "enum": values }), move |value| {
        let expected = || {
            let quoted: Vec<_> = values.iter().map(|value| format!("'{value}'")).collect();
            quoted.join(" | ")
        };
        let Value::String(text) = value else {
            return Err(unexpected(&expected(), value));
        };
        text.parse().map_err(|_| {
            let expected = expected();
            vec![format!(
                "Invalid enum value. Expected {expected}, received '{text}'"
            )]
        })
    })
}
