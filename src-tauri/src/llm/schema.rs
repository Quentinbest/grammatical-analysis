use serde_json::{json, Value};

/// Provider-agnostic structured output schema specification.
#[derive(Debug, Clone, PartialEq)]
pub struct StructuredOutputSpec {
    pub name: String,
    pub schema: Value,
}

fn build_token_schema(kind: &str) -> Value {
    json!({
        "type": "object",
        "properties": {
            "kind": { "type": "string", "enum": [kind] },
            "id": { "type": "string" },
            "text": { "type": "string" },
            "role": { "$ref": "#/$defs/r" },
            "subLabel": { "$ref": "#/$defs/ns" },
            "star": { "$ref": "#/$defs/nb" },
            "antecedentIndex": { "$ref": "#/$defs/oi" },
            "note": { "type": "string" }
        },
        "required": ["kind", "id", "text", "role", "note"],
        "additionalProperties": false
    })
}

fn build_clause_level(nested_clause_ref: Option<&str>) -> Value {
    let mut item_variants = vec![
        json!({ "$ref": "#/$defs/st" }),
        json!({ "$ref": "#/$defs/g" }),
        json!({ "$ref": "#/$defs/cn" }),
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
            "pattern": { "$ref": "#/$defs/p" },
            "connector": { "$ref": "#/$defs/ns" },
            "omittedHint": { "$ref": "#/$defs/ns" },
            "star": { "$ref": "#/$defs/nb" },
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

/// Shared `$defs` for syntax trees used by both Pass 1 (`grammar_card_json_schema`)
/// and Pass 2 (`alternative_parse_json_schema`). Keeps `mt` (`token`) and `st` (`sub-token`)
/// strictly separate and caps clause nesting to 4 non-recursive levels (`c1`..`c4`).
fn shared_tree_defs() -> Value {
    json!({
        "ns": { "type": ["string", "null"] },
        "nb": { "type": ["boolean", "null"] },
        "r": { "type": "string", "enum": ["subj", "pred", "obj", "comp", "mod"] },
        "oi": { "type": ["integer", "null"], "enum": [1, 2, 3, null] },
        "p": {
            "type": ["string", "null"],
            "enum": ["S+V", "S+V+O", "S+V+O+O", "S+V+C", "S+V+O+C", null]
        },
        "mt": build_token_schema("token"),
        "st": build_token_schema("sub-token"),
        "g": {
            "type": "object",
            "properties": {
                "kind": { "type": "string", "enum": ["gap"] },
                "id": { "type": "string" },
                "index": { "type": "integer", "enum": [1, 2, 3] },
                "note": { "type": "string" }
            },
            "required": ["kind", "id", "index", "note"],
            "additionalProperties": false
        },
        "cn": {
            "type": "object",
            "properties": {
                "kind": { "type": "string", "enum": ["connector"] },
                "id": { "type": "string" },
                "text": { "type": "string" },
                "badge": { "type": "string" },
                "subLabel": { "$ref": "#/$defs/ns" },
                "star": { "$ref": "#/$defs/nb" },
                "note": { "type": "string" }
            },
            "required": ["kind", "id", "text", "badge", "note"],
            "additionalProperties": false
        },
        "pt": {
            "type": "object",
            "properties": {
                "kind": { "type": "string", "enum": ["punct"] },
                "text": { "type": "string" }
            },
            "required": ["kind", "text"],
            "additionalProperties": false
        },
        "c4": build_clause_level(None),
        "c3": build_clause_level(Some("#/$defs/c4")),
        "c2": build_clause_level(Some("#/$defs/c3")),
        "c1": build_clause_level(Some("#/$defs/c2"))
    })
}

fn parts_array_schema() -> Value {
    json!({
        "type": "array",
        "minItems": 1,
        "items": {
            "anyOf": [
                { "$ref": "#/$defs/mt" },
                { "$ref": "#/$defs/c1" },
                { "$ref": "#/$defs/cn" },
                { "$ref": "#/$defs/pt" }
            ]
        }
    })
}

/// Build the JSON Schema for Pass 1 `StructuredGrammarCard` using compacted `$defs`
/// with bounded 4-level non-recursive clause nesting to stay under 4,500 bytes.
pub fn grammar_card_json_schema() -> StructuredOutputSpec {
    let schema = json!({
        "$defs": shared_tree_defs(),
        "type": "object",
        "properties": {
            "sourceText": { "$ref": "#/$defs/ns" },
            "meaning": { "type": "string" },
            "sentencePattern": { "$ref": "#/$defs/p" },
            "parts": parts_array_schema(),
            "recombination": { "type": "string" },
            "caveatNote": { "$ref": "#/$defs/ns" },
            "ambiguityNote": { "$ref": "#/$defs/ns" },
            "bookRef": {
                "type": ["object", "null"],
                "properties": {
                    "chapter": { "type": "string" },
                    "section": { "type": "string" },
                    "passageId": { "$ref": "#/$defs/ns" }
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

/// Build the JSON Schema for Pass 2 on-demand `AlternativeParseResult` reusing
/// `shared_tree_defs()` to stay under 4,500 bytes.
pub fn alternative_parse_json_schema() -> StructuredOutputSpec {
    let schema = json!({
        "$defs": shared_tree_defs(),
        "type": "object",
        "properties": {
            "hasAlternative": { "type": "boolean" },
            "explanation": { "type": "string" },
            "alternative": {
                "type": ["object", "null"],
                "properties": {
                    "label": { "type": "string" },
                    "meaning": { "type": "string" },
                    "sentencePattern": { "$ref": "#/$defs/p" },
                    "parts": parts_array_schema(),
                    "recombination": { "type": "string" }
                },
                "required": ["label", "meaning", "parts", "recombination"],
                "additionalProperties": false
            }
        },
        "required": ["hasAlternative", "explanation", "alternative"],
        "additionalProperties": false
    });

    StructuredOutputSpec {
        name: "alternative_grammar_parse".to_string(),
        schema,
    }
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
        println!("Pass 1 grammar_card_json_schema size: {} bytes", serialized.len());
        assert!(
            serialized.len() <= 4500,
            "Pass 1 schema size {} bytes exceeded 4500-byte budget",
            serialized.len()
        );
        assert!(serialized.contains("\"$defs\""));
        assert!(serialized.contains("\"parts\""));
        assert!(serialized.contains("\"recombination\""));
        assert!(serialized.contains("\"ambiguityNote\""));
        assert_eq!(spec.schema["$defs"]["mt"]["properties"]["kind"]["enum"], json!(["token"]));
        assert_eq!(spec.schema["$defs"]["st"]["properties"]["kind"]["enum"], json!(["sub-token"]));
        assert_eq!(
            spec.schema["$defs"]["c4"]["properties"]["items"]["items"]["anyOf"]
                .as_array()
                .map(|v| v.len()),
            Some(3),
            "c4 must be non-recursive leaf clause"
        );
    }

    #[test]
    fn alternative_parse_schema_reuses_shared_defs_and_stays_under_4500_bytes() {
        let spec = alternative_parse_json_schema();
        assert_eq!(spec.name, "alternative_grammar_parse");
        assert_eq!(spec.schema["type"], "object");
        let serialized = serde_json::to_string(&spec.schema).unwrap();
        println!("Pass 2 alternative_parse_json_schema size: {} bytes", serialized.len());
        assert!(
            serialized.len() <= 4500,
            "Pass 2 schema size {} bytes exceeded 4500-byte budget",
            serialized.len()
        );
        assert_eq!(
            spec.schema["required"],
            json!(["hasAlternative", "explanation", "alternative"])
        );
        assert_eq!(spec.schema["$defs"]["mt"]["properties"]["kind"]["enum"], json!(["token"]));
        assert_eq!(spec.schema["$defs"]["st"]["properties"]["kind"]["enum"], json!(["sub-token"]));
        assert_eq!(
            spec.schema["properties"]["alternative"]["type"],
            json!(["object", "null"])
        );
        assert_eq!(
            spec.schema["$defs"]["c4"]["properties"]["items"]["items"]["anyOf"]
                .as_array()
                .map(|v| v.len()),
            Some(3),
            "c4 must be non-recursive leaf clause"
        );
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
