use near_abi::AbiRoot;
use schemars::schema::{RootSchema, Schema};
use serde_json::json;

fn generated_schema() -> anyhow::Result<RootSchema> {
    let mut schema_gen = schemars::r#gen::SchemaGenerator::default();
    let mut root = schema_gen.root_schema_for::<AbiRoot>();
    root.schema.subschemas().if_schema = Some(Box::new(serde_json::from_value::<Schema>(json!({
        "properties": {
            "schema_version": {"pattern": "^0\\.4\\."}
        },
        "required": ["schema_version"]
    }))?));
    root.schema.subschemas().then_schema =
        Some(Box::new(serde_json::from_value::<Schema>(json!({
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
        }))?));
    Ok(root)
}

fn main() -> anyhow::Result<()> {
    println!("{}", serde_json::to_string_pretty(&generated_schema()?)?);
    Ok(())
}
