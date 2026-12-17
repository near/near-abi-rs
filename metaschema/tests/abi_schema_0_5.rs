use near_abi::__private::{AbiCombineErrorKind, ChunkedAbiEntry};
use near_abi::{AbiFunction, AbiFunctionKind, AbiJsonParameter, AbiMetadata, AbiParameters};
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
fn current_metaschema_validates_body_schema_and_rejects_invalid_json_parameters() {
    let current_metaschema: Value =
        serde_json::from_str(include_str!("../near-abi-current-schema.json")).unwrap();
    let validator = jsonschema::validator_for(&current_metaschema).unwrap();

    let mixed = ChunkedAbiEntry::combine(vec![named_chunk("named"), body_schema_chunk()])
        .unwrap()
        .into_abi_root(AbiMetadata::default());
    let mixed = serde_json::to_value(mixed).unwrap();
    assert_eq!(mixed["schema_version"], "0.5.0");
    assert!(validator.is_valid(&mixed));

    let named = ChunkedAbiEntry::combine(vec![named_chunk("named")])
        .unwrap()
        .into_abi_root(AbiMetadata::default());
    let named = serde_json::to_value(named).unwrap();
    assert_eq!(named["schema_version"], "0.4.0");
    assert!(validator.is_valid(&named));

    let mut both = named.clone();
    both["body"]["functions"][0]["params"]["body_schema"] = json!({"type": "string"});
    assert!(!validator.is_valid(&both));

    let mut neither = named;
    neither["body"]["functions"][0]["params"] = json!({"serialization_type": "json"});
    assert!(!validator.is_valid(&neither));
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
