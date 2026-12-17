use borsh::schema::{
    BorshSchemaContainer, Declaration, Definition, DiscriminantValue, Fields, VariantName,
};
use schemars::JsonSchema;
use schemars::schema::{RootSchema, Schema};
use semver::Version;
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use std::collections::{BTreeMap, HashMap};

#[doc(hidden)]
#[cfg(feature = "__chunked-entries")]
#[path = "private.rs"]
pub mod __private;

// Keep in sync with SCHEMA_VERSION below.
const SCHEMA_SEMVER: Version = Version {
    major: 0,
    minor: 5,
    patch: 0,
    pre: semver::Prerelease::EMPTY,
    build: semver::BuildMetadata::EMPTY,
};

const LEGACY_SCHEMA_VERSION: &str = "0.4.0";

/// Newest version of the ABI schema format this crate reads and writes.
pub const SCHEMA_VERSION: &str = "0.5.0";

/// Contract ABI.
#[derive(Clone, Serialize, Debug, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AbiRoot {
    /// Semver of the ABI schema format.
    pub schema_version: String,
    /// Metadata information about the contract.
    pub metadata: AbiMetadata,
    /// Core ABI information (functions and types).
    pub body: AbiBody,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AbiRootRepr {
    #[serde(deserialize_with = "ensure_current_version")]
    schema_version: String,
    metadata: AbiMetadata,
    body: AbiBody,
}

impl<'de> Deserialize<'de> for AbiRoot {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let repr = AbiRootRepr::deserialize(deserializer)?;
        validate_body_schema_version(&repr.schema_version, &repr.body)
            .map_err(de::Error::custom)?;
        Ok(Self {
            schema_version: repr.schema_version,
            metadata: repr.metadata,
            body: repr.body,
        })
    }
}

pub(crate) fn is_supported_schema_version(version: &Version) -> bool {
    version.major == 0 && matches!(version.minor, 4 | 5)
}

fn ensure_current_version<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let unchecked = String::deserialize(d)?;
    let version = Version::parse(&unchecked)
        .map_err(|_| de::Error::custom("expected `schema_version` to be a valid semver value"))?;
    if !is_supported_schema_version(&version) {
        if version < SCHEMA_SEMVER {
            return Err(de::Error::custom(format!(
                "expected `schema_version` to be ~0.4 or ~0.5, but got {}: consider re-generating your ABI file with a newer version of SDK and cargo-near",
                version
            )));
        } else {
            return Err(de::Error::custom(format!(
                "expected `schema_version` to be ~0.4 or ~0.5, but got {}: consider upgrading near-abi to a newer version",
                version
            )));
        }
    }
    Ok(unchecked)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BodySchemaVersionError {
    pub(crate) function: String,
    pub(crate) schema_version: String,
}

impl std::fmt::Display for BodySchemaVersionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "function `{}` declares schema_version {}; body_schema requires schema_version 0.5",
            self.function, self.schema_version
        )
    }
}

pub(crate) fn validate_body_schema_version(
    schema_version: &str,
    body: &AbiBody,
) -> Result<(), BodySchemaVersionError> {
    if Version::parse(schema_version).is_ok_and(|version| version.major == 0 && version.minor == 4)
    {
        if let Some(function) = body
            .functions
            .iter()
            .find(|function| matches!(&function.params, AbiParameters::JsonBody { .. }))
        {
            return Err(BodySchemaVersionError {
                function: function.name.clone(),
                schema_version: schema_version.to_string(),
            });
        }
    }
    Ok(())
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq, Default, JsonSchema)]
pub struct BuildInfo {
    /// The compiler (versioned) that was used to build the contract.
    pub compiler: String,
    /// The build tool (versioned) that was used to build the contract.
    pub builder: String,
    /// The docker image (versioned) where the contract was built.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq, Default, JsonSchema)]
pub struct AbiMetadata {
    /// The name of the smart contract.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The version of the smart contract.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The authors of the smart contract.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<String>,
    /// The information about how this contract was built.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<BuildInfo>,
    /// The SHA-256 hash of the contract WASM code in Base58 format.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wasm_hash: Option<String>,
    /// Other arbitrary metadata.
    #[serde(default, flatten, skip_serializing_if = "HashMap::is_empty")]
    pub other: HashMap<String, String>,
}

/// Core ABI information.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AbiBody {
    /// ABIs of all contract's functions.
    pub functions: Vec<AbiFunction>,
    /// Root JSON Schema containing all types referenced in the functions.
    pub root_schema: RootSchema,
}

impl AbiBody {
    /// Returns the schema version required to represent this body.
    pub fn required_schema_version(&self) -> &'static str {
        if self
            .functions
            .iter()
            .any(|function| matches!(&function.params, AbiParameters::JsonBody { .. }))
        {
            SCHEMA_VERSION
        } else {
            LEGACY_SCHEMA_VERSION
        }
    }
}

/// ABI of a single function.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AbiFunction {
    pub name: String,
    /// Human-readable documentation parsed from the source file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doc: Option<String>,
    /// Function kind that regulates whether the function has to be invoked from a transaction.
    pub kind: AbiFunctionKind,
    /// List of modifiers affecting the function.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modifiers: Vec<AbiFunctionModifier>,
    /// Type identifiers of the function parameters.
    #[serde(default, skip_serializing_if = "AbiParameters::is_empty")]
    pub params: AbiParameters,
    /// Type identifiers of the callbacks of the function.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub callbacks: Vec<AbiType>,
    /// Type identifier of the vararg callbacks of the function.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub callbacks_vec: Option<AbiType>,
    /// Return type identifier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<AbiType>,
}

/// Function kind regulates whether this function's invocation requires a transaction (so-called
/// call functions) or not (view functions).
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum AbiFunctionKind {
    View,
    Call,
}

/// Function can have multiple modifiers that can change its semantics.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum AbiFunctionModifier {
    /// Init functions can be used to initialize the state of the contract.
    Init,
    /// Private functions can only be called from the contract containing them. Usually, when a
    /// contract has to have a callback for a remote cross-contract call, this callback method
    /// should only be called by the contract itself.
    Private,
    /// Payable functions can accept token transfer together with the function call.
    /// This is done so that contracts can define a fee in tokens that needs to be payed when
    /// they are used.
    Payable,
}

/// A list of function parameters sharing the same serialization type.
#[derive(Clone, Debug, PartialEq)]
pub enum AbiParameters {
    Json {
        args: Vec<AbiJsonParameter>,
    },
    JsonBody {
        /// The schema of the entire JSON input, which callers serialize directly without wrapping
        /// it in named args.
        body_schema: Schema,
    },
    Borsh {
        args: Vec<AbiBorshParameter>,
    },
}

#[derive(Deserialize)]
#[serde(
    tag = "serialization_type",
    rename_all = "lowercase",
    deny_unknown_fields
)]
enum AbiParametersRepr {
    Json {
        args: Option<Vec<AbiJsonParameter>>,
        body_schema: Option<Schema>,
    },
    Borsh {
        args: Vec<AbiBorshParameter>,
    },
}

impl Serialize for AbiParameters {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_struct("AbiParameters", 2)?;
        match self {
            Self::Json { args } => {
                state.serialize_field("serialization_type", "json")?;
                state.serialize_field("args", args)?;
            }
            Self::JsonBody { body_schema } => {
                state.serialize_field("serialization_type", "json")?;
                state.serialize_field("body_schema", body_schema)?;
            }
            Self::Borsh { args } => {
                state.serialize_field("serialization_type", "borsh")?;
                state.serialize_field("args", args)?;
            }
        }
        state.end()
    }
}

impl<'de> Deserialize<'de> for AbiParameters {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        match AbiParametersRepr::deserialize(deserializer)? {
            AbiParametersRepr::Json { args, body_schema } => match (args, body_schema) {
                (Some(args), None) => Ok(Self::Json { args }),
                (None, Some(body_schema)) => Ok(Self::JsonBody { body_schema }),
                _ => Err(de::Error::custom(
                    "JSON parameters require exactly one of `args` and `body_schema`",
                )),
            },
            AbiParametersRepr::Borsh { args } => Ok(Self::Borsh { args }),
        }
    }
}

impl Default for AbiParameters {
    fn default() -> Self {
        // JSON was picked arbitrarily for the default value, but generally it does not matter
        // whether this is JSON or Borsh.
        AbiParameters::Json { args: Vec::new() }
    }
}

impl AbiParameters {
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Json { args } => args.is_empty(),
            Self::JsonBody { .. } => false,
            Self::Borsh { args } => args.is_empty(),
        }
    }
}

impl JsonSchema for AbiParameters {
    fn schema_name() -> String {
        "AbiParameters".to_string()
    }

    fn json_schema(schema_gen: &mut schemars::r#gen::SchemaGenerator) -> Schema {
        let json_args = schema_gen.subschema_for::<Vec<AbiJsonParameter>>();
        let json_body = schema_gen.subschema_for::<Schema>();
        let borsh_args = schema_gen.subschema_for::<Vec<AbiBorshParameter>>();
        let mut schema_object = schemars::schema::SchemaObject {
            subschemas: Some(Box::new(schemars::schema::SubschemaValidation {
                one_of: Some(vec![
                    abi_parameters_variant_schema(schema_gen, "json", "args", json_args),
                    abi_parameters_variant_schema(schema_gen, "json", "body_schema", json_body),
                    abi_parameters_variant_schema(schema_gen, "borsh", "args", borsh_args),
                ]),
                ..Default::default()
            })),
            ..Default::default()
        };
        schema_object.metadata().description =
            Some("A list of function parameters sharing the same serialization type.".to_string());
        schema_object.into()
    }
}

fn abi_parameters_variant_schema(
    schema_gen: &mut schemars::r#gen::SchemaGenerator,
    serialization_type: &str,
    property_name: &str,
    property_schema: Schema,
) -> Schema {
    let mut schema_object = schemars::schema::SchemaObject {
        instance_type: Some(schemars::schema::InstanceType::Object.into()),
        ..Default::default()
    };
    let object_validation = schema_object.object();
    let mut serialization_type_schema =
        <String as JsonSchema>::json_schema(schema_gen).into_object();
    serialization_type_schema.enum_values = Some(vec![serialization_type.into()]);
    object_validation.properties.insert(
        "serialization_type".to_string(),
        serialization_type_schema.into(),
    );
    object_validation
        .properties
        .insert(property_name.to_string(), property_schema);
    object_validation
        .required
        .insert("serialization_type".to_string());
    object_validation.required.insert(property_name.to_string());
    object_validation.additional_properties = Some(Schema::Bool(false).into());
    schema_object.into()
}

/// Information about a single named JSON function parameter.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AbiJsonParameter {
    /// Parameter name (e.g. `p1` in `fn foo(p1: u32) {}`).
    pub name: String,
    /// JSON Subschema that represents this type (can be an inline primitive, a reference to the root schema and a few other corner-case things).
    pub type_schema: Schema,
}

/// Information about a single named Borsh function parameter.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AbiBorshParameter {
    /// Parameter name (e.g. `p1` in `fn foo(p1: u32) {}`).
    pub name: String,
    /// Inline Borsh schema that represents this type.
    #[serde(with = "BorshSchemaContainerDef")]
    pub type_schema: BorshSchemaContainer,
}

impl JsonSchema for AbiBorshParameter {
    fn schema_name() -> String {
        "AbiBorshParameter".to_string()
    }

    fn json_schema(schema_gen: &mut schemars::r#gen::SchemaGenerator) -> Schema {
        let mut name_schema_object = <String as JsonSchema>::json_schema(schema_gen).into_object();
        name_schema_object.metadata().description =
            Some("Parameter name (e.g. `p1` in `fn foo(p1: u32) {}`).".to_string());

        let mut type_schema_object = Schema::Bool(true).into_object();
        type_schema_object.metadata().description =
            Some("Inline Borsh schema that represents this type.".to_string());

        let mut schema_object = schemars::schema::SchemaObject {
            instance_type: Some(schemars::schema::InstanceType::Object.into()),
            ..Default::default()
        };
        schema_object.metadata().description =
            Some("Information about a single named Borsh function parameter.".to_string());
        let object_validation = schema_object.object();
        object_validation
            .properties
            .insert("name".to_string(), name_schema_object.into());
        object_validation
            .properties
            // TODO: Narrow to BorshSchemaContainer once it derives JsonSchema
            .insert("type_schema".to_string(), type_schema_object.into());
        object_validation.required.insert("name".to_string());
        object_validation.required.insert("type_schema".to_string());
        object_validation.additional_properties =
            Some(schemars::schema::Schema::Bool(false).into());
        schema_object.into()
    }
}

/// Information about a single type (e.g. return type).
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(tag = "serialization_type")]
#[serde(rename_all = "lowercase")]
#[serde(deny_unknown_fields)]
pub enum AbiType {
    Json {
        /// JSON Subschema that represents this type (can be an inline primitive, a reference to the root schema and a few other corner-case things).
        type_schema: Schema,
    },
    Borsh {
        /// Inline Borsh schema that represents this type.
        #[serde(with = "BorshSchemaContainerDef")]
        type_schema: BorshSchemaContainer,
    },
}

impl JsonSchema for AbiType {
    fn schema_name() -> String {
        "AbiType".to_string()
    }

    fn json_schema(schema_gen: &mut schemars::r#gen::SchemaGenerator) -> Schema {
        let mut json_abi_type = schemars::schema::SchemaObject::default();
        let json_abi_schema = json_abi_type.object();
        json_abi_schema
            .properties
            .insert("serialization_type".to_string(), {
                let schema = <String as JsonSchema>::json_schema(schema_gen);
                let mut schema = schema.into_object();
                schema.enum_values = Some(vec!["json".into()]);
                schema.into()
            });
        json_abi_schema.properties.insert(
            "type_schema".to_string(),
            schema_gen.subschema_for::<Schema>(),
        );
        json_abi_schema
            .required
            .insert("serialization_type".to_string());
        json_abi_schema.required.insert("type_schema".to_string());
        json_abi_schema.additional_properties = Some(schemars::schema::Schema::Bool(false).into());

        let mut borsh_abi_type = schemars::schema::SchemaObject::default();
        let borsh_abi_schema = borsh_abi_type.object();
        borsh_abi_schema
            .properties
            .insert("serialization_type".to_string(), {
                let schema = <String as JsonSchema>::json_schema(schema_gen);
                let mut schema = schema.into_object();
                schema.enum_values = Some(vec!["borsh".into()]);
                schema.into()
            });
        borsh_abi_schema
            .properties
            // TODO: Narrow to BorshSchemaContainer once it derives JsonSchema
            .insert(
                "type_schema".to_string(),
                schemars::schema::SchemaObject::default().into(),
            );
        borsh_abi_schema
            .required
            .insert("serialization_type".to_string());
        borsh_abi_schema.required.insert("type_schema".to_string());
        borsh_abi_schema.additional_properties = Some(schemars::schema::Schema::Bool(false).into());

        let mut schema_object = schemars::schema::SchemaObject {
            subschemas: Some(Box::new(schemars::schema::SubschemaValidation {
                one_of: Some(vec![
                    json_abi_type.into(),
                    borsh_abi_type.into(), // TODO: Narrow to BorshSchemaContainer once it derives JsonSchema
                ]),
                ..Default::default()
            })),
            ..Default::default()
        };
        schema_object.metadata().description =
            Some("Information about a single type (e.g. return type).".to_string());
        schema_object.into()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "BorshSchemaContainer")]
struct BorshSchemaContainerDef {
    #[serde(getter = "borsh_serde::getters::declaration")]
    declaration: Declaration,
    #[serde(with = "borsh_serde", getter = "borsh_serde::getters::definitions")]
    definitions: BTreeMap<Declaration, Definition>,
}

impl From<BorshSchemaContainerDef> for BorshSchemaContainer {
    fn from(value: BorshSchemaContainerDef) -> Self {
        Self::new(value.declaration, value.definitions)
    }
}

/// This submodules follows <https://serde.rs/remote-derive.html> to derive Serialize/Deserialize for
/// `BorshSchemaContainer` parameters. The top-level serialization type is `BTreeMap<Declaration, Definition>`
/// for the sake of being easily plugged into `BorshSchemaContainerDef` (see its parameters).
mod borsh_serde {
    use super::*;
    use serde::ser::SerializeMap;
    use serde::{Deserializer, Serializer};
    pub mod getters {
        use super::*;

        pub fn declaration(obj: &BorshSchemaContainer) -> &Declaration {
            obj.declaration()
        }

        pub fn definitions(obj: &BorshSchemaContainer) -> BTreeMap<Declaration, Definition> {
            let definitions: BTreeMap<Declaration, Definition> = obj
                .definitions()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            definitions
        }
    }

    #[derive(Serialize, Deserialize)]
    #[serde(remote = "Definition")]
    enum DefinitionDef {
        Primitive(u8),
        Sequence {
            length_width: u8,
            length_range: core::ops::RangeInclusive<u64>,
            elements: Declaration,
        },
        #[serde(with = "transparent")]
        Tuple {
            elements: Vec<Declaration>,
        },
        Enum {
            tag_width: u8,
            variants: Vec<(DiscriminantValue, VariantName, Declaration)>,
        },
        #[serde(with = "transparent_fields")]
        Struct {
            fields: Fields,
        },
    }

    #[derive(Serialize, Deserialize)]
    struct HelperDefinition(#[serde(with = "DefinitionDef")] Definition);

    /// #[serde(transparent)] does not support enum variants, so we have to use a custom ser/de impls for now.
    /// See <https://github.com/serde-rs/serde/issues/2092>.
    mod transparent {
        use serde::{Deserialize, Deserializer, Serialize, Serializer};

        pub fn serialize<T, S>(field: &T, serializer: S) -> Result<S::Ok, S::Error>
        where
            T: Serialize,
            S: Serializer,
        {
            serializer.serialize_some(&field)
        }

        pub fn deserialize<'de, T, D>(deserializer: D) -> Result<T, D::Error>
        where
            T: Deserialize<'de>,
            D: Deserializer<'de>,
        {
            T::deserialize(deserializer)
        }
    }

    /// Since `Fields` itself does not implement `Serialization`/`Deserialization`, we can't use
    /// `transparent` in combination with `#[serde(with = "...")]. Instead we have do it in this
    /// roundabout way.
    mod transparent_fields {
        use borsh::schema::{Declaration, FieldName, Fields};
        use serde::{Deserialize, Deserializer, Serialize, Serializer};

        #[derive(Serialize, Deserialize)]
        #[serde(remote = "Fields", untagged)]
        enum FieldsDef {
            NamedFields(Vec<(FieldName, Declaration)>),
            UnnamedFields(Vec<Declaration>),
            Empty,
        }

        #[derive(Serialize, Deserialize)]
        struct HelperFields(#[serde(with = "FieldsDef")] Fields);

        pub fn serialize<S>(fields: &Fields, serializer: S) -> Result<S::Ok, S::Error>
        where
            S: Serializer,
        {
            HelperFields(fields.clone()).serialize(serializer)
        }

        pub fn deserialize<'de, D>(deserializer: D) -> Result<Fields, D::Error>
        where
            D: Deserializer<'de>,
        {
            Ok(HelperFields::deserialize(deserializer)?.0)
        }
    }

    pub fn serialize<S>(
        map: &BTreeMap<Declaration, Definition>,
        serializer: S,
    ) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map_ser = serializer.serialize_map(Some(map.len()))?;
        for (k, v) in map {
            map_ser.serialize_entry(k, &HelperDefinition(v.clone()))?;
        }
        map_ser.end()
    }

    pub fn deserialize<'de, D>(
        deserializer: D,
    ) -> Result<BTreeMap<Declaration, Definition>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let map = BTreeMap::<Declaration, HelperDefinition>::deserialize(deserializer)?;
        Ok(map
            .into_iter()
            .map(|(k, HelperDefinition(v))| (k, v))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use borsh::BorshSchema;

    fn get_definitions(type_schema: &BorshSchemaContainer) -> BTreeMap<Declaration, Definition> {
        let definitions: BTreeMap<Declaration, Definition> = type_schema
            .definitions()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        definitions
    }

    fn test_function(name: &str, params: AbiParameters) -> AbiFunction {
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

    #[test]
    fn test_serde_abitype_borsh_array() {
        let abi_type = AbiType::Borsh {
            type_schema: borsh::schema_container_of::<[u32; 2]>(),
        };
        let expected_json_str = serde_json::to_string_pretty(&abi_type).unwrap();
        insta::assert_snapshot!(expected_json_str);

        if let AbiType::Borsh { type_schema } = serde_json::from_str(&expected_json_str).unwrap() {
            assert_eq!(type_schema.declaration(), "[u32; 2]");
            let definitions = get_definitions(&type_schema);
            assert_eq!(definitions.len(), 2);
            assert_eq!(
                definitions.get("[u32; 2]").unwrap(),
                &Definition::Sequence {
                    length_width: 0,
                    length_range: 2..=2,
                    elements: "u32".to_string()
                }
            );

            assert_eq!(definitions.get("u32").unwrap(), &Definition::Primitive(4));
        } else {
            panic!("Unexpected serialization type")
        }
    }

    #[test]
    fn test_serde_abitype_borsh_sequence() {
        let abi_type = AbiType::Borsh {
            type_schema: borsh::schema_container_of::<Vec<u32>>(),
        };
        let expected_json_str = serde_json::to_string_pretty(&abi_type).unwrap();
        insta::assert_snapshot!(expected_json_str);

        if let AbiType::Borsh { type_schema } = serde_json::from_str(&expected_json_str).unwrap() {
            assert_eq!(type_schema.declaration(), "Vec<u32>");
            let definitions = get_definitions(&type_schema);
            assert_eq!(definitions.len(), 2);
            assert_eq!(
                definitions.get("Vec<u32>").unwrap(),
                &Definition::Sequence {
                    length_width: Definition::DEFAULT_LENGTH_WIDTH,
                    length_range: Definition::DEFAULT_LENGTH_RANGE,
                    elements: "u32".to_string()
                }
            );
            assert_eq!(definitions.get("u32").unwrap(), &Definition::Primitive(4));
        } else {
            panic!("Unexpected serialization type")
        }
    }

    #[test]
    fn test_serde_abitype_borsh_tuple() {
        let abi_type = AbiType::Borsh {
            type_schema: borsh::schema_container_of::<(u32, u32)>(),
        };
        let expected_json_str = serde_json::to_string_pretty(&abi_type).unwrap();
        insta::assert_snapshot!(expected_json_str);

        if let AbiType::Borsh { type_schema } = serde_json::from_str(&expected_json_str).unwrap() {
            assert_eq!(type_schema.declaration(), "(u32, u32)");
            let definitions = get_definitions(&type_schema);
            assert_eq!(definitions.len(), 2);
            assert_eq!(
                definitions.get("(u32, u32)").unwrap(),
                &Definition::Tuple {
                    elements: vec!["u32".to_string(), "u32".to_string()]
                }
            );
            assert_eq!(definitions.get("u32").unwrap(), &Definition::Primitive(4));
        } else {
            panic!("Unexpected serialization type")
        }
    }

    #[test]
    fn test_serde_abitype_borsh_enum() {
        #[derive(BorshSchema)]
        enum Either {
            _Left(u32),
            _Right(u32),
        }
        let abi_type = AbiType::Borsh {
            type_schema: borsh::schema_container_of::<Either>(),
        };
        let expected_json_str = serde_json::to_string_pretty(&abi_type).unwrap();
        insta::assert_snapshot!(expected_json_str);

        if let AbiType::Borsh { type_schema } = serde_json::from_str(&expected_json_str).unwrap() {
            assert_eq!(type_schema.declaration(), "Either");
            let definitions = get_definitions(&type_schema);
            assert_eq!(definitions.len(), 4);
            assert_eq!(
                definitions.get("Either").unwrap(),
                &Definition::Enum {
                    tag_width: 1,
                    variants: vec![
                        (0, "_Left".to_string(), "Either___Left".to_string()),
                        (1, "_Right".to_string(), "Either___Right".to_string())
                    ]
                }
            );
        } else {
            panic!("Unexpected serialization type")
        }
    }

    #[test]
    fn test_serde_abitype_borsh_struct_named() {
        #[derive(BorshSchema)]
        struct Pair {
            _first: u32,
            _second: u32,
        }
        let abi_type = AbiType::Borsh {
            type_schema: borsh::schema_container_of::<Pair>(),
        };
        let expected_json_str = serde_json::to_string_pretty(&abi_type).unwrap();
        insta::assert_snapshot!(expected_json_str);

        if let AbiType::Borsh { type_schema } = serde_json::from_str(&expected_json_str).unwrap() {
            assert_eq!(type_schema.declaration(), "Pair");
            let definitions = get_definitions(&type_schema);
            assert_eq!(definitions.len(), 2);
            assert_eq!(
                definitions.get("Pair").unwrap(),
                &Definition::Struct {
                    fields: Fields::NamedFields(vec![
                        ("_first".to_string(), "u32".to_string()),
                        ("_second".to_string(), "u32".to_string())
                    ])
                }
            );
        } else {
            panic!("Unexpected serialization type")
        }
    }

    #[test]
    fn test_serde_abitype_borsh_struct_unnamed() {
        #[derive(BorshSchema)]
        struct Pair(u32, u32);
        let abi_type = AbiType::Borsh {
            type_schema: borsh::schema_container_of::<Pair>(),
        };
        let expected_json_str = serde_json::to_string_pretty(&abi_type).unwrap();
        insta::assert_snapshot!(expected_json_str);

        if let AbiType::Borsh { type_schema } = serde_json::from_str(&expected_json_str).unwrap() {
            assert_eq!(type_schema.declaration(), "Pair");
            let definitions = get_definitions(&type_schema);
            assert_eq!(definitions.len(), 2);
            assert_eq!(
                definitions.get("Pair").unwrap(),
                &Definition::Struct {
                    fields: Fields::UnnamedFields(vec!["u32".to_string(), "u32".to_string()])
                }
            );
        } else {
            panic!("Unexpected serialization type")
        }
    }

    #[test]
    fn test_serde_abitype_borsh_struct_empty() {
        #[derive(BorshSchema)]
        struct Unit;
        let abi_type = AbiType::Borsh {
            type_schema: borsh::schema_container_of::<Unit>(),
        };
        let expected_json_str = serde_json::to_string_pretty(&abi_type).unwrap();
        insta::assert_snapshot!(expected_json_str);

        if let AbiType::Borsh { type_schema } = serde_json::from_str(&expected_json_str).unwrap() {
            assert_eq!(type_schema.declaration(), "Unit");
            let definitions = get_definitions(&type_schema);
            assert_eq!(definitions.len(), 1);
            assert_eq!(
                definitions.get("Unit").unwrap(),
                &Definition::Struct {
                    fields: Fields::Empty
                }
            );
        } else {
            panic!("Unexpected serialization type")
        }
    }

    #[test]
    fn test_de_error_abitype_unknown_fields() {
        let json = r#"
          {
            "serialization_type": "borsh",
            "extra": "blah-blah",
            "type_schema": {
              "declaration": "Unit",
              "definitions": {
                "Unit": {
                  "Struct": null
                }
              }
            }
          }
        "#;
        serde_json::from_str::<AbiType>(json)
            .expect_err("Expected deserialization to fail due to unknown field");
    }

    #[test]
    fn test_serde_abiborshparameter_struct_empty() {
        #[derive(BorshSchema)]
        struct Unit;
        let expected_param = AbiBorshParameter {
            name: "foo".to_string(),
            type_schema: borsh::schema_container_of::<Unit>(),
        };

        let expected_json_str = serde_json::to_string_pretty(&expected_param).unwrap();
        insta::assert_snapshot!(expected_json_str);

        let param = serde_json::from_str::<AbiBorshParameter>(&expected_json_str).unwrap();
        assert_eq!(param.name, "foo");
        assert_eq!(param.type_schema.declaration(), "Unit");
        let definitions = get_definitions(&param.type_schema);
        assert_eq!(definitions.len(), 1);
        assert_eq!(
            definitions.get("Unit").unwrap(),
            &Definition::Struct {
                fields: Fields::Empty
            }
        );
    }

    #[test]
    fn test_de_error_abiborshparameter_unknown_fields() {
        let json = r#"
          {
            "name": "foo",
            "extra": "blah-blah",
            "type_schema": {
              "declaration": "Unit",
              "definitions": {
                "Unit": {
                  "Struct": null
                }
              }
            }
          }
        "#;
        serde_json::from_str::<AbiBorshParameter>(json)
            .expect_err("Expected deserialization to fail due to unknown field");
    }

    #[test]
    fn test_de_abiroot_correct_version() {
        let json = format!(
            r#"
            {{
                "schema_version": "{}",
                "metadata": {{}},
                "body": {{
                    "functions": [],
                    "root_schema": {{}}
                }}
            }}
            "#,
            SCHEMA_VERSION
        );
        let abi_root = serde_json::from_str::<AbiRoot>(&json).unwrap();
        assert_eq!(abi_root.schema_version, SCHEMA_VERSION);
    }

    #[test]
    fn test_de_error_abiroot_older_version() {
        let json = r#"
          {
            "schema_version": "0.0.1",
            "metadata": {},
            "body": {
                "functions": [],
                "root_schema": {}
            }
          }
        "#;
        let err = serde_json::from_str::<AbiRoot>(json)
            .expect_err("Expected deserialization to fail due to schema version mismatch");
        assert!(err.to_string().contains(
            "expected `schema_version` to be ~0.4 or ~0.5, but got 0.0.1: consider re-generating your ABI file with a newer version of SDK and cargo-near"
        ));
    }

    #[test]
    fn test_de_error_abiroot_newer_version() {
        let json = r#"
          {
            "schema_version": "99.99.99",
            "metadata": {},
            "body": {
                "functions": [],
                "root_schema": {}
            }
          }
        "#;
        let err = serde_json::from_str::<AbiRoot>(json)
            .expect_err("Expected deserialization to fail due to schema version mismatch");
        assert!(
            err.to_string()
                .contains("expected `schema_version` to be ~0.4 or ~0.5, but got 99.99.99: consider upgrading near-abi to a newer version")
        );
    }

    #[test]
    fn abi_parameters_named_args_round_trip() {
        let input = serde_json::json!({
            "serialization_type": "json",
            "args": [{
                "name": "request",
                "type_schema": {"type": "string"}
            }]
        });
        let parameters = serde_json::from_value::<AbiParameters>(input.clone()).unwrap();
        let serialized = serde_json::to_string_pretty(&parameters).unwrap();
        insta::assert_snapshot!(serialized);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&serialized).unwrap(),
            input
        );
    }

    #[test]
    fn abi_parameters_borsh_args_round_trip() {
        let parameters = AbiParameters::Borsh {
            args: vec![AbiBorshParameter {
                name: "value".to_string(),
                type_schema: borsh::schema_container_of::<u32>(),
            }],
        };
        let serialized = serde_json::to_string_pretty(&parameters).unwrap();
        insta::assert_snapshot!(serialized);
        assert_eq!(
            serde_json::from_str::<AbiParameters>(&serialized).unwrap(),
            parameters
        );
    }

    #[test]
    fn abi_parameters_json_body_round_trips_inline_and_referenced_schemas() {
        let inline_input = serde_json::json!({
            "serialization_type": "json",
            "body_schema": {"type": "string"}
        });
        let inline = serde_json::from_value::<AbiParameters>(inline_input.clone()).unwrap();
        assert!(matches!(&inline, AbiParameters::JsonBody { .. }));
        let inline_serialized = serde_json::to_string_pretty(&inline).unwrap();
        insta::assert_snapshot!("inline_body_schema", inline_serialized);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&inline_serialized).unwrap(),
            inline_input
        );

        let reference_input = serde_json::json!({
            "serialization_type": "json",
            "body_schema": {"$ref": "#/definitions/Request"}
        });
        let reference = serde_json::from_value::<AbiParameters>(reference_input.clone()).unwrap();
        assert!(matches!(&reference, AbiParameters::JsonBody { .. }));
        let reference_serialized = serde_json::to_string_pretty(&reference).unwrap();
        insta::assert_snapshot!("referenced_body_schema", reference_serialized);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&reference_serialized).unwrap(),
            reference_input
        );
    }

    #[test]
    fn abi_parameters_json_requires_exactly_one_input_shape() {
        for input in [
            serde_json::json!({
                "serialization_type": "json",
                "args": [],
                "body_schema": {"type": "string"}
            }),
            serde_json::json!({"serialization_type": "json"}),
        ] {
            let error = serde_json::from_value::<AbiParameters>(input).unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("exactly one of `args` and `body_schema`")
            );
        }
    }

    #[test]
    fn abi_parameters_reject_body_schema_for_borsh() {
        let error = serde_json::from_value::<AbiParameters>(serde_json::json!({
            "serialization_type": "borsh",
            "args": [],
            "body_schema": {"type": "string"}
        }))
        .unwrap_err();
        assert!(error.to_string().contains("unknown field `body_schema`"));
    }

    #[test]
    fn abi_root_rejects_body_schema_in_schema_0_4() {
        let error = serde_json::from_value::<AbiRoot>(serde_json::json!({
            "schema_version": "0.4.0",
            "metadata": {},
            "body": {
                "functions": [{
                    "name": "execute",
                    "kind": "call",
                    "params": {
                        "serialization_type": "json",
                        "body_schema": {"type": "string"}
                    }
                }],
                "root_schema": {}
            }
        }))
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("function `execute` declares schema_version 0.4.0; body_schema requires schema_version 0.5")
        );
    }

    #[test]
    fn abi_root_accepts_named_args_in_schema_0_4_and_0_5() {
        for schema_version in ["0.4.0", "0.5.0"] {
            let root = serde_json::from_value::<AbiRoot>(serde_json::json!({
                "schema_version": schema_version,
                "metadata": {},
                "body": {
                    "functions": [{
                        "name": "execute",
                        "kind": "call",
                        "params": {"serialization_type": "json", "args": []}
                    }],
                    "root_schema": {}
                }
            }))
            .unwrap();
            assert_eq!(root.schema_version, schema_version);
            assert!(matches!(
                &root.body.functions[0].params,
                AbiParameters::Json { .. }
            ));
        }
    }

    #[test]
    fn abi_body_required_schema_version_tracks_json_body() {
        let named_body = AbiBody {
            functions: vec![test_function(
                "named",
                AbiParameters::Json { args: Vec::new() },
            )],
            root_schema: serde_json::from_value(serde_json::json!({})).unwrap(),
        };
        let body_schema_body = AbiBody {
            functions: vec![test_function(
                "whole_body",
                AbiParameters::JsonBody {
                    body_schema: serde_json::from_value(serde_json::json!({"type": "string"}))
                        .unwrap(),
                },
            )],
            root_schema: serde_json::from_value(serde_json::json!({})).unwrap(),
        };
        assert!(!body_schema_body.functions[0].params.is_empty());
        assert_eq!(named_body.required_schema_version(), "0.4.0");
        assert_eq!(body_schema_body.required_schema_version(), "0.5.0");
    }
}
