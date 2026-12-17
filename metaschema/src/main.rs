use near_abi::AbiRoot;
use serde_json::{Value, json};

fn generated_schema() -> anyhow::Result<Value> {
    let mut schema_gen = schemars::r#gen::SchemaGenerator::default();
    let mut schema = serde_json::to_value(schema_gen.root_schema_for::<AbiRoot>())?;
    let schema_object = schema
        .as_object_mut()
        .expect("the generated ABI root schema is an object");
    schema_object.insert(
        "if".to_string(),
        json!({
            "properties": {
                "schema_version": {"pattern": "^0\\.4\\."}
            },
            "required": ["schema_version"]
        }),
    );
    schema_object.insert(
        "then".to_string(),
        json!({
            "properties": {
                "body": {
                    "properties": {
                        "functions": {
                            "items": {
                                "properties": {
                                    "params": {
                                        "not": {"required": ["body_schema"]}
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }),
    );
    Ok(schema)
}

fn main() -> anyhow::Result<()> {
    println!("{}", serde_json::to_string_pretty(&generated_schema()?)?);
    Ok(())
}
