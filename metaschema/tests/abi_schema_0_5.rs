use near_abi::__private::{AbiCombineErrorKind, ChunkedAbiEntry};
use near_abi::{
    AbiFunction, AbiFunctionKind, AbiJsonParameter, AbiMetadata, AbiParameters, AbiRoot,
};
use schemars::r#gen::SchemaGenerator;
use schemars::schema::{RootSchema, Schema};
use serde_json::{Value, json};

fn root_schema() -> RootSchema {
    SchemaGenerator::default().into_root_schema_for::<String>()
}

fn schema(value: Value) -> Schema {
    serde_json::from_value(value).unwrap()
}

fn function(name: &str, params: AbiParameters) -> AbiFunction {
    AbiFunction {
        name: name.to_string(),
        doc: None,
        kind: AbiFunctionKind::Call,
        modifiers: Vec::new(),
        params,
        callbacks: Vec::new(),
        callbacks_vec: None,
        result: None,
    }
}

fn named_chunk(name: &str) -> ChunkedAbiEntry {
    ChunkedAbiEntry::new(
        vec![function(
            name,
            AbiParameters::Json {
                args: vec![AbiJsonParameter {
                    name: "value".to_string(),
                    type_schema: schema(json!({"type": "string"})),
                }],
            },
        )],
        root_schema(),
    )
}

fn body_schema_chunk() -> ChunkedAbiEntry {
    let mut root_schema = root_schema();
    root_schema.definitions.insert(
        "Request".to_string(),
        schema(json!({
            "type": "object",
            "properties": {"id": {"type": "string"}}
        })),
    );
    ChunkedAbiEntry::new(
        vec![function(
            "whole_body",
            AbiParameters::JsonBody {
                body_schema: schema(json!({"$ref": "#/definitions/Request"})),
            },
        )],
        root_schema,
    )
}

fn chunk_with_request_schema(request_schema: Value) -> ChunkedAbiEntry {
    let mut root_schema = root_schema();
    root_schema
        .definitions
        .insert("Request".to_string(), schema(request_schema));
    ChunkedAbiEntry::new(Vec::new(), root_schema)
}

fn params_cases() -> Vec<(&'static str, Value, bool)> {
    vec![
        (
            "JSON named args",
            json!({"serialization_type": "json", "args": []}),
            true,
        ),
        (
            "Borsh args",
            json!({"serialization_type": "borsh", "args": []}),
            true,
        ),
        (
            "inline JSON body object",
            json!({
                "serialization_type": "json",
                "body_schema": {
                    "type": "object",
                    "properties": {"value": {"type": "string"}}
                }
            }),
            true,
        ),
        (
            "JSON body reference",
            json!({
                "serialization_type": "json",
                "body_schema": {"$ref": "#/definitions/Request"}
            }),
            true,
        ),
        (
            "JSON body true",
            json!({"serialization_type": "json", "body_schema": true}),
            true,
        ),
        (
            "JSON args and body_schema",
            json!({
                "serialization_type": "json",
                "args": [],
                "body_schema": {"type": "string"}
            }),
            false,
        ),
        (
            "JSON args and null body_schema",
            json!({
                "serialization_type": "json",
                "args": [],
                "body_schema": null
            }),
            false,
        ),
        (
            "JSON null args and body_schema",
            json!({
                "serialization_type": "json",
                "args": null,
                "body_schema": {"type": "string"}
            }),
            false,
        ),
        (
            "JSON with neither",
            json!({"serialization_type": "json"}),
            false,
        ),
        (
            "JSON null body_schema",
            json!({"serialization_type": "json", "body_schema": null}),
            false,
        ),
        (
            "Borsh with body_schema",
            json!({"serialization_type": "borsh", "body_schema": {"type": "string"}}),
            false,
        ),
        (
            "Borsh args and body_schema",
            json!({
                "serialization_type": "borsh",
                "args": [],
                "body_schema": {"type": "string"}
            }),
            false,
        ),
        (
            "unknown extra key",
            json!({"serialization_type": "json", "args": [], "extra": true}),
            false,
        ),
        (
            "unknown serialization_type",
            json!({"serialization_type": "other", "args": []}),
            false,
        ),
    ]
}

fn abi_document(schema_version: &str, params: Value) -> Value {
    json!({
        "schema_version": schema_version,
        "metadata": {},
        "body": {
            "functions": [{
                "name": "execute",
                "kind": "call",
                "params": params
            }],
            "root_schema": {}
        }
    })
}

#[test]
fn combine_mixed_chunks_preserves_body_schema_refs_in_either_order() {
    let named = named_chunk("named");
    let body_schema = body_schema_chunk();

    for entries in [
        vec![named.clone(), body_schema.clone()],
        vec![body_schema.clone(), named.clone()],
    ] {
        let combined = ChunkedAbiEntry::combine(entries).unwrap();
        assert_eq!(combined.schema_version, "0.5.0");
        assert_eq!(
            combined
                .body
                .functions
                .iter()
                .map(|function| function.name.as_str())
                .collect::<Vec<_>>(),
            vec!["named", "whole_body"]
        );
        let named_function = &combined.body.functions[0];
        let named_params = serde_json::to_value(&named_function.params).unwrap();
        assert!(named_params.get("args").is_some());

        let body_function = &combined.body.functions[1];
        let AbiParameters::JsonBody { body_schema } = &body_function.params else {
            panic!("expected whole-body JSON parameters")
        };
        assert_eq!(
            serde_json::to_value(body_schema).unwrap()["$ref"],
            "#/definitions/Request"
        );

        let combined_root_schema = serde_json::to_value(&combined.body.root_schema).unwrap();
        assert_eq!(
            combined_root_schema["definitions"]["Request"]["type"],
            "object"
        );
        let reference_schema = json!({
            "$schema": "http://json-schema.org/draft-07/schema#",
            "$ref": "#/definitions/Request",
            "definitions": combined_root_schema["definitions"].clone()
        });
        let reference_validator = jsonschema::validator_for(&reference_schema).unwrap();
        assert!(reference_validator.is_valid(&json!({"id": "request-1"})));
        assert!(!reference_validator.is_valid(&json!("not an object")));
    }
}

#[test]
fn combine_rejects_conflicting_definitions_in_either_order() {
    let string_definition = chunk_with_request_schema(json!({"type": "string"}));
    let integer_definition = chunk_with_request_schema(json!({"type": "integer"}));

    for entries in [
        vec![string_definition.clone(), integer_definition.clone()],
        vec![integer_definition, string_definition],
    ] {
        let error = ChunkedAbiEntry::combine(entries).unwrap_err();
        assert_eq!(
            error.kind(),
            &AbiCombineErrorKind::ConflictingDefinition {
                name: "Request".to_string()
            }
        );
        assert_eq!(
            error.to_string(),
            "ABI chunks define `Request` differently; give the conflicting types distinct schema names"
        );
    }
}

#[test]
fn combine_accepts_identical_definitions() {
    let definition = chunk_with_request_schema(json!({"type": "string"}));
    let combined = ChunkedAbiEntry::combine(vec![definition.clone(), definition]).unwrap();

    assert_eq!(
        serde_json::to_value(&combined.body.root_schema).unwrap()["definitions"]["Request"],
        json!({"type": "string"})
    );
}

#[test]
fn combine_named_chunks_emits_schema_0_4_and_empty_combine_does_not_panic() {
    let combined =
        ChunkedAbiEntry::combine(vec![named_chunk("first"), named_chunk("second")]).unwrap();
    assert_eq!(combined.schema_version, "0.4.0");

    let empty = ChunkedAbiEntry::combine(Vec::<ChunkedAbiEntry>::new()).unwrap();
    assert_eq!(empty.schema_version, "0.4.0");
    assert!(empty.body.functions.is_empty());
}

#[test]
fn combine_reports_sorted_deduplicated_unsupported_versions() {
    let mut first = named_chunk("first");
    first.schema_version = "0.9.0".to_string();
    let mut second = named_chunk("second");
    second.schema_version = "1.0.0".to_string();
    let mut duplicate = named_chunk("duplicate");
    duplicate.schema_version = "0.9.0".to_string();

    let error = ChunkedAbiEntry::combine(vec![first, second, duplicate]).unwrap_err();
    assert_eq!(
        error.kind(),
        &AbiCombineErrorKind::UnsupportedSchemaVersion {
            found: vec!["0.9.0".to_string(), "1.0.0".to_string()]
        }
    );
    assert!(error.to_string().contains("0.4.x and 0.5.x"));
    assert!(
        error
            .to_string()
            .contains("upgrade near-abi or regenerate the ABI")
    );
}

#[test]
fn combine_rejects_body_schema_in_a_schema_0_4_chunk() {
    let mut entry = body_schema_chunk();
    entry.schema_version = "0.4.0".to_string();

    let error = ChunkedAbiEntry::combine(vec![entry]).unwrap_err();
    assert_eq!(
        error.kind(),
        &AbiCombineErrorKind::BodySchemaRequiresSchemaVersion {
            function: "whole_body".to_string(),
            schema_version: "0.4.0".to_string(),
        }
    );
}

#[test]
fn chunked_reader_rejects_body_schema_in_schema_0_4() {
    let mut entry = serde_json::to_value(body_schema_chunk()).unwrap();
    entry["schema_version"] = json!("0.4.0");

    let error = serde_json::from_value::<ChunkedAbiEntry>(entry).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("function `whole_body` declares schema_version 0.4.0; body_schema requires schema_version 0.5")
    );
}

#[test]
fn params_cases_match_reader_and_round_trip_valid_values() {
    for (name, params, valid) in params_cases() {
        let parsed = serde_json::from_value::<AbiParameters>(params.clone());
        assert_eq!(parsed.is_ok(), valid, "{name}");
        if valid {
            assert_eq!(
                serde_json::to_value(parsed.unwrap()).unwrap(),
                params,
                "{name}"
            );
        }
    }

    let params = params_cases()
        .into_iter()
        .find(|(name, _, _)| *name == "JSON with neither")
        .unwrap()
        .1;
    let error = serde_json::from_value::<AbiParameters>(params).unwrap_err();
    assert!(
        error.to_string().contains(
            "JSON params with exactly one of `args` or `body_schema`, or Borsh params with `args`"
        ),
        "{error}"
    );
}

#[test]
fn params_cases_match_current_metaschema() {
    let current_metaschema: Value =
        serde_json::from_str(include_str!("../near-abi-current-schema.json")).unwrap();
    let validator = jsonschema::validator_for(&current_metaschema).unwrap();

    for (name, params, valid) in params_cases() {
        let document = abi_document("0.5.0", params);
        assert_eq!(validator.is_valid(&document), valid, "{name}");
    }
}

#[test]
fn current_metaschema_and_reader_gate_body_schema_by_version() {
    let current_metaschema: Value =
        serde_json::from_str(include_str!("../near-abi-current-schema.json")).unwrap();
    let validator = jsonschema::validator_for(&current_metaschema).unwrap();
    let body_schema = json!({
        "serialization_type": "json",
        "body_schema": {"type": "object"}
    });
    let named_params = json!({"serialization_type": "json", "args": []});

    for schema_version in ["0.4.0", "0.5.0"] {
        let named = abi_document(schema_version, named_params.clone());
        assert!(
            serde_json::from_value::<AbiRoot>(named.clone()).is_ok(),
            "{schema_version}"
        );
        assert!(validator.is_valid(&named), "{schema_version}");
    }

    for (schema_version, valid) in [("0.4.0", false), ("0.5.0", true)] {
        let document = abi_document(schema_version, body_schema.clone());
        assert_eq!(
            serde_json::from_value::<AbiRoot>(document.clone()).is_ok(),
            valid,
            "{schema_version}"
        );
        assert_eq!(validator.is_valid(&document), valid, "{schema_version}");
    }
}

#[test]
fn schema_0_4_reader_accepts_named_output_and_rejects_schema_0_5() {
    let named = named_chunk("named").into_abi_root(AbiMetadata::default());
    let named = serde_json::to_string(&named).unwrap();
    let old_reader = serde_json::from_str::<near_abi_0_4::AbiRoot>(&named).unwrap();
    assert_eq!(old_reader.schema_version, "0.4.0");

    let body_schema = body_schema_chunk().into_abi_root(AbiMetadata::default());
    let body_schema = serde_json::to_string(&body_schema).unwrap();
    let error = serde_json::from_str::<near_abi_0_4::AbiRoot>(&body_schema).unwrap_err();
    assert!(error.to_string().contains("consider upgrading near-abi"));
}
