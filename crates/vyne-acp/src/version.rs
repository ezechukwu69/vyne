//! Choosing the version a connection speaks, at `initialize`.
//!
//! Vyne asks for the highest version it is allowed to (2 when the agent's setting says
//! so, else 1). The agent answers with the highest it speaks at or below that. An answer
//! of 1 to a request for 2 is a v1-only agent and is served by the v1 handlers; an answer
//! above what was asked, or one Vyne does not speak, ends the connection. Error -32022
//! says that no version fits, naming the versions asked for and offered. After this a
//! connection speaks one version only and nothing is translated between them.

use serde_json::{Value, json};

use crate::rpc::RpcError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Version {
    V1 = 1,
    V2 = 2,
}

impl Version {
    pub fn number(self) -> u32 {
        self as u32
    }

    fn of(number: u64) -> Option<Self> {
        match number {
            1 => Some(Self::V1),
            2 => Some(Self::V2),
            _ => None,
        }
    }
}

/// Why no version was settled on. `Display` is the sentence shown to the user.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// Error -32022: what Vyne asked for and what the agent offers.
    Unsupported { asked: u32, offered: Vec<u32> },
    /// The agent answered a version Vyne does not speak, or one above the one asked.
    Answered { asked: u32, answered: u64 },
    /// Any other error, or an answer that is not one.
    Failed(String),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported { asked, offered } => {
                let offered: Vec<String> = offered.iter().map(u32::to_string).collect();
                write!(
                    f,
                    "The agent speaks no ACP version Vyne asked for. Vyne asked for version {asked}; \
                     the agent offers {}.",
                    if offered.is_empty() {
                        "none it names".to_owned()
                    } else {
                        offered.join(", ")
                    }
                )
            }
            Self::Answered { asked, answered } => write!(
                f,
                "Vyne asked for ACP version {asked} and the agent answered {answered}, which Vyne \
                 does not speak here. Vyne speaks versions 1 and 2."
            ),
            Self::Failed(why) => write!(f, "The agent did not start: {why}"),
        }
    }
}

/// The `initialize` parameters for a request of this version. Vyne says what it can
/// serve: on v1, reading and writing text files and terminals when `files` (a headless
/// run says no); on v2 those APIs do not exist, so only its identity goes.
pub fn initialize_params(asked: Version, files: bool) -> Value {
    let me = json!({"name": "vyne", "title": "Vyne", "version": env!("CARGO_PKG_VERSION")});
    match asked {
        Version::V1 => json!({
            "protocolVersion": 1,
            "clientCapabilities": {
                "fs": {"readTextFile": files, "writeTextFile": files},
                "terminal": files,
            },
            "clientInfo": me,
        }),
        Version::V2 => json!({"protocolVersion": 2, "info": me, "capabilities": {}}),
    }
}

/// Reads the answer to `initialize`. Returns the version settled on and the answer.
pub fn settle(
    asked: Version,
    answer: Result<Value, RpcError>,
) -> Result<(Version, Value), Refused> {
    let asked_number = asked.number();
    match answer {
        Err(error) if error.code == RpcError::UNSUPPORTED_VERSION => {
            let offered = error
                .data
                .as_ref()
                .and_then(|data| data["supported"].as_array())
                .map(|list| {
                    list.iter()
                        .filter_map(Value::as_u64)
                        .map(|n| n as u32)
                        .collect()
                })
                .unwrap_or_default();
            Err(Refused::Unsupported {
                asked: asked_number,
                offered,
            })
        }
        Err(error) => Err(Refused::Failed(error.to_string())),
        Ok(answer) => {
            let Some(answered) = answer["protocolVersion"].as_u64() else {
                return Err(Refused::Failed(
                    "it answered without a protocolVersion".to_owned(),
                ));
            };
            match Version::of(answered) {
                Some(version) if version <= asked => Ok((version, answer)),
                _ => Err(Refused::Answered {
                    asked: asked_number,
                    answered,
                }),
            }
        }
    }
}
