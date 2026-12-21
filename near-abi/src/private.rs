use super::{
    AbiBody, AbiFunction, AbiMetadata, AbiRoot, BodySchemaVersionError, RootSchema,
    ensure_current_version, is_supported_schema_version, validate_body_schema_version,
};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt;

/// Core ABI information, with schema version and identity hash.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(try_from = "ChunkedAbiEntryRepr")]
pub struct ChunkedAbiEntry {
    /// Semver of the ABI schema format.
    pub schema_version: String,
    #[serde(flatten)]
    pub body: AbiBody,
}

#[derive(Deserialize)]
struct ChunkedAbiEntryRepr {
    #[serde(deserialize_with = "ensure_current_version")]
    schema_version: String,
    #[serde(flatten)]
    body: AbiBody,
}

impl TryFrom<ChunkedAbiEntryRepr> for ChunkedAbiEntry {
    type Error = BodySchemaVersionError;

    fn try_from(repr: ChunkedAbiEntryRepr) -> Result<Self, Self::Error> {
        validate_body_schema_version(&repr.schema_version, &repr.body)?;
        Ok(Self {
            schema_version: repr.schema_version,
            body: repr.body,
        })
    }
}

impl ChunkedAbiEntry {
    pub fn new(functions: Vec<AbiFunction>, root_schema: RootSchema) -> ChunkedAbiEntry {
        let body = AbiBody {
            functions,
            root_schema,
        };
        Self {
            schema_version: body.required_schema_version().to_string(),
            body,
        }
    }

    pub fn combine<I: IntoIterator<Item = ChunkedAbiEntry>>(
        entries: I,
    ) -> Result<ChunkedAbiEntry, AbiCombineError> {
        let mut functions = Vec::<AbiFunction>::new();

        let mut schema_gen = schemars::r#gen::SchemaGenerator::default();
        let definitions = schema_gen.definitions_mut();

        let mut unsupported_versions = BTreeSet::new();
        let mut conflicting_definitions = BTreeSet::new();
        let mut body_schema_error = None;

        for entry in entries {
            let supported = Version::parse(&entry.schema_version)
                .is_ok_and(|version| is_supported_schema_version(&version));
            if !supported {
                unsupported_versions.insert(entry.schema_version.clone());
            }
            if body_schema_error.is_none() {
                if let Err(error) = validate_body_schema_version(&entry.schema_version, &entry.body)
                {
                    body_schema_error = Some(error);
                }
            }

            // Update resulting JSON Schema
            for (name, incoming_schema) in &entry.body.root_schema.definitions {
                if let Some(existing_schema) = definitions.get(name) {
                    if existing_schema != incoming_schema {
                        conflicting_definitions.insert(name.clone());
                    }
                }
            }
            definitions.extend(entry.body.root_schema.definitions.to_owned());

            // Update resulting function list
            functions.extend(entry.body.functions);
        }

        if !unsupported_versions.is_empty() {
            return Err(AbiCombineError {
                kind: AbiCombineErrorKind::UnsupportedSchemaVersion {
                    found: unsupported_versions.into_iter().collect(),
                },
            });
        }

        if let Some(error) = body_schema_error {
            return Err(AbiCombineError {
                kind: AbiCombineErrorKind::BodySchemaRequiresSchemaVersion {
                    function: error.function,
                    schema_version: error.schema_version,
                },
            });
        }

        if let Some(name) = conflicting_definitions.into_iter().next() {
            return Err(AbiCombineError {
                kind: AbiCombineErrorKind::ConflictingDefinition { name },
            });
        }

        // Sort the function list for readability
        functions.sort_by(|x, y| x.name.cmp(&y.name));

        let body = AbiBody {
            functions,
            root_schema: schema_gen.into_root_schema_for::<String>(),
        };
        Ok(ChunkedAbiEntry {
            schema_version: body.required_schema_version().to_string(),
            body,
        })
    }

    pub fn into_abi_root(self, metadata: AbiMetadata) -> AbiRoot {
        AbiRoot {
            schema_version: self.schema_version,
            metadata,
            body: self.body,
        }
    }
}

#[derive(Eq, Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AbiCombineError {
    #[serde(flatten)]
    kind: AbiCombineErrorKind,
}

impl AbiCombineError {
    pub fn kind(&self) -> &AbiCombineErrorKind {
        &self.kind
    }
}

impl std::error::Error for AbiCombineError {}
impl fmt::Display for AbiCombineError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.kind.fmt(f)
    }
}

#[derive(Eq, Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AbiCombineErrorKind {
    UnsupportedSchemaVersion {
        found: Vec<String>,
    },
    BodySchemaRequiresSchemaVersion {
        function: String,
        schema_version: String,
    },
    ConflictingDefinition {
        name: String,
    },
}

impl fmt::Display for AbiCombineErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::UnsupportedSchemaVersion { found } => write!(
                f,
                "unsupported ABI schema version(s): {}; supported versions are 0.4.x and 0.5.x; upgrade near-abi or regenerate the ABI",
                found.join(", ")
            ),
            Self::BodySchemaRequiresSchemaVersion {
                function,
                schema_version,
            } => fmt::Display::fmt(
                &BodySchemaVersionError {
                    function: function.clone(),
                    schema_version: schema_version.clone(),
                },
                f,
            ),
            Self::ConflictingDefinition { name } => write!(
                f,
                "ABI chunks define `{name}` differently; give the conflicting types distinct schema names"
            ),
        }
    }
}
