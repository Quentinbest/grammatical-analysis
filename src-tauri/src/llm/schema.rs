use serde_json::{json, Value};

/// Provider-agnostic structured output schema specification.
#[derive(Debug, Clone, PartialEq)]
pub struct StructuredOutputSpec {
    pub name: String,
    pub schema: Value,
}

/// Build the JSON Schema for `StructuredGrammarCard` using `$defs`-shared leaf definitions
/// with bounded 4-level `ClauseGroup` nesting (non-recursive) to stay under 4.5 KB per request.
pub fn grammar_card_json_schema() -> StructuredOutputSpec {
    let token_base = |kind: &str| {
        json!({
            "type": "object",
            "properties": {
                "kind": { "type": "string", "enum": [kind] },
                "id": { "type": "string" },
                "text": { "type": "string" },
                "role": { "type": "string", "enum": ["subj", "pred", "obj", "comp", "mod"] },
                "subLabel": { "type": ["string", "null"] },
                "star": { "type": ["boolean", "null"] },
                "antecedentIndex": { "type": ["integer", "null"], "enum": [1, 2, 3, null] },
                "note": { "type": "string" }
            },
            "required": ["kind", "id", "text", "role", "note"],
            "additionalProperties": false
        })
    };

    let gap_slot = json!({
        "type": "object",
        "properties": {
            "kind": { "type": "string", "enum": ["gap"] },
            "id": { "type": "string" },
            "index": { "type": "integer", "enum": [1, 2, 3] },
            "note": { "type": "string" }
        },
        "required": ["kind", "id", "index", "note"],
        "additionalProperties": false
    });

    let connector = json!({
        "type": "object",
        "properties": {
            "kind": { "type": "string", "enum": ["connector"] },
            "id": { "type": "string" },
            "text": { "type": "string" },
            "badge": { "type": "string" },
            "subLabel": { "type": ["string", "null"] },
            "star": { "type": ["boolean", "null"] },
            "note": { "type": "string" }
        },
        "required": ["kind", "id", "text", "badge", "note"],
        "additionalProperties": false
    });

    let punct = json!({
        "type": "object",
        "properties": {
            "kind": { "type": "string", "enum": ["punct"] },
            "text": { "type": "string" }
        },
        "required": ["kind", "text"],
        "additionalProperties": false
    });

    let clause_d4 = build_clause_level(None);
    let clause_d3 = build_clause_level(Some("#/$defs/clauseD4"));
    let clause_d2 = build_clause_level(Some("#/$defs/clauseD3"));
    let clause_d1 = build_clause_level(Some("#/$defs/clauseD2"));

    let schema = json!({
        "$defs": {
            "pattern": {
                "type": ["string", "null"],
                "enum": ["S+V", "S+V+O", "S+V+O+O", "S+V+C", "S+V+O+C", null]
            },
            "mainToken": token_base("token"),
            "subToken": token_base("sub-token"),
            "gapSlot": gap_slot,
            "connector": connector,
            "punct": punct,
            "clauseD4": clause_d4,
            "clauseD3": clause_d3,
            "clauseD2": clause_d2,
            "clauseD1": clause_d1
        },
        "type": "object",
        "properties": {
            "sourceText": { "type": ["string", "null"] },
            "meaning": { "type": "string" },
            "sentencePattern": { "$ref": "#/$defs/pattern" },
            "parts": {
                "type": "array",
                "minItems": 1,
                "items": {
                    "anyOf": [
                        { "$ref": "#/$defs/mainToken" },
                        { "$ref": "#/$defs/clauseD1" },
                        { "$ref": "#/$defs/connector" },
                        { "$ref": "#/$defs/punct" }
                    ]
                }
            },
            "recombination": { "type": "string" },
            "caveatNote": { "type": ["string", "null"] },
            "bookRef": {
                "type": ["object", "null"],
                "properties": {
                    "chapter": { "type": "string" },
                    "section": { "type": "string" },
                    "passageId": { "type": ["string", "null"] }
                },
                "required": ["chapter", "section"],
                "additionalProperties": false
            }
        },
        "required": ["meaning", "parts", "recombination"],
        "additionalProperties": false
    });

    StructuredOutputSpec {
        name: "structured_grammar_card".to_string(),
        schema,
    }
}

fn build_clause_level(nested_clause_ref: Option<&str>) -> Value {
    let mut item_variants = vec![
        json!({ "$ref": "#/$defs/subToken" }),
        json!({ "$ref": "#/$defs/gapSlot" }),
        json!({ "$ref": "#/$defs/connector" }),
    ];
    if let Some(child_ref) = nested_clause_ref {
        item_variants.push(json!({ "$ref": child_ref }));
    }
    json!({
        "type": "object",
        "properties": {
            "kind": { "type": "string", "enum": ["clause"] },
            "id": { "type": "string" },
            "badge": { "type": "string" },
            "pattern": { "$ref": "#/$defs/pattern" },
            "connector": { "type": ["string", "null"] },
            "omittedHint": { "type": ["string", "null"] },
            "star": { "type": ["boolean", "null"] },
            "items": {
                "type": "array",
                "minItems": 1,
                "items": {
                    "anyOf": item_variants
                }
            }
        },
        "required": ["kind", "id", "badge", "items"],
        "additionalProperties": false
    })
}

/// Detect provider HTTP 400/422 errors indicating that structured-output schema parameters
/// are unsupported by the selected model or gateway so the caller can retry once without them.
pub fn is_schema_unsupported_status_error(status: u16, body: &str) -> bool {
    if status != 400 && status != 422 {
        return false;
    }
    let lower = body.to_ascii_lowercase();
    lower.contains("response_format")
        || lower.contains("response_schema")
        || lower.contains("json_schema")
        || lower.contains("json schema")
        || lower.contains("invalid schema")
        || lower.contains("additionalproperties")
        || lower.contains("$defs")
        || lower.contains("output_config")
        || lower.contains("structured output")
        || lower.contains("chatrequest.format")
        || (lower.contains("unmarshal") && lower.contains("format"))
        || (lower.contains("format") && lower.contains("schema"))
        || ((lower.contains("invalid argument") || lower.contains("invalid_argument"))
            && (lower.contains("schema") || lower.contains("format") || lower.contains("json")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grammar_card_schema_uses_shared_defs_and_stays_under_4500_bytes() {
        let spec = grammar_card_json_schema();
        assert_eq!(spec.name, "structured_grammar_card");
        assert_eq!(spec.schema["type"], "object");
        let serialized = serde_json::to_string(&spec.schema).unwrap();
        assert!(
            serialized.len() <= 4500,
            "schema size {} bytes exceeded 4500-byte budget",
            serialized.len()
        );
        assert!(serialized.contains("\"$defs\""));
        assert!(serialized.contains("\"parts\""));
        assert!(serialized.contains("\"recombination\""));
    }

    #[test]
    fn detects_provider_schema_rejection_errors() {
        assert!(is_schema_unsupported_status_error(
            400,
            r#"{"error":{"message":"response_format json_schema is not supported by this model"}}"#
        ));
        assert!(is_schema_unsupported_status_error(
            422,
            "unknown field `output_config`"
        ));
        assert!(is_schema_unsupported_status_error(
            400,
            r#"json: cannot unmarshal object into Go struct field ChatRequest.format of type string"#
        ));
        assert!(is_schema_unsupported_status_error(
            400,
            r#"Invalid JSON payload received. Unknown name "additionalProperties" at 'generation_config'"#
        ));
        assert!(is_schema_unsupported_status_error(
            400,
            r#"{"error":{"status":"INVALID_ARGUMENT","message":"unsupported response_schema"}}"#
        ));
        assert!(!is_schema_unsupported_status_error(401, "response_format"));
        assert!(!is_schema_unsupported_status_error(400, "invalid model name"));
    }
}
