use rmcp::model::ErrorData;
use serde_json::Value;

/// Validates a JSON `Value` against a JSON Schema object.
pub fn validate_against_schema(
    value: &Value,
    schema: &serde_json::Map<String, Value>,
) -> Result<(), ErrorData> {
    let schema_value = Value::Object(schema.clone());
    let validator = jsonschema::validator_for(&schema_value).map_err(|e| {
        ErrorData::internal_error(
            format!("failed to compile tool input schema: {e}"),
            Some(Value::String(e.to_string())),
        )
    })?;

    if let Err(_error) = validator.validate(value) {
        let messages: Vec<String> = validator
            .iter_errors(value)
            .map(|e: jsonschema::ValidationError<'_>| e.to_string())
            .collect();
        return Err(ErrorData::invalid_params(
            format!("invalid tool arguments: {}", messages.join("; ")),
            Some(Value::Array(
                messages.into_iter().map(Value::String).collect(),
            )),
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn valid_object_passes() {
        let schema = json!({
            "type": "object",
            "properties": {
                "a": { "type": "integer" }
            },
            "required": ["a"]
        })
        .as_object()
        .unwrap()
        .clone();
        assert!(validate_against_schema(&json!({"a": 1}), &schema).is_ok());
    }

    #[test]
    fn missing_required_field_fails() {
        let schema = json!({
            "type": "object",
            "properties": {
                "a": { "type": "integer" }
            },
            "required": ["a"]
        })
        .as_object()
        .unwrap()
        .clone();
        let err = validate_against_schema(&json!({}), &schema).unwrap_err();
        assert!(err.message.contains("invalid tool arguments"));
    }

    #[test]
    fn wrong_type_fails() {
        let schema = json!({
            "type": "object",
            "properties": {
                "a": { "type": "integer" }
            }
        })
        .as_object()
        .unwrap()
        .clone();
        let err = validate_against_schema(&json!({"a": "not an integer"}), &schema).unwrap_err();
        assert!(err.message.contains("invalid tool arguments"));
    }
}
