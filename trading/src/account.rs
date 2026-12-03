//! Account actions an agent key may sign: `setReferrer` and `agentSetAbstraction`.

use serde::{Deserialize, Serialize, Serializer};

use crate::Error;

wire_tag!(
    /// `"setReferrer"`.
    SetReferrerTag,
    "setReferrer"
);
wire_tag!(
    /// `"agentSetAbstraction"`.
    AgentSetAbstractionTag,
    "agentSetAbstraction"
);

/// The `setReferrer` action: `{type, code}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "crate::parse::RawSetReferrer")]
pub struct SetReferrer {
    #[serde(rename = "type")]
    kind: SetReferrerTag,
    code: String,
}

impl SetReferrer {
    /// Sets the account's referral code to `code`, as given (the exchange reads it).
    ///
    /// # Errors
    ///
    /// [`Error::EmptyReferrerCode`] if `code` is empty.
    pub fn new(code: &str) -> Result<Self, Error> {
        if code.is_empty() {
            return Err(Error::EmptyReferrerCode);
        }
        Ok(Self {
            kind: SetReferrerTag,
            code: code.to_owned(),
        })
    }

    /// The referral code.
    #[must_use]
    pub fn code(&self) -> &str {
        &self.code
    }
}

/// The account abstraction mode, as `agentSetAbstraction` sets it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Abstraction {
    /// `"i"`: no abstraction.
    Disabled,
    /// `"u"`: one unified account.
    UnifiedAccount,
    /// `"p"`: portfolio margin.
    PortfolioMargin,
}

impl Abstraction {
    /// The wire text: `"i"`, `"u"` or `"p"`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "i",
            Self::UnifiedAccount => "u",
            Self::PortfolioMargin => "p",
        }
    }
}

/// A plain string in both JSON and `MessagePack`, whatever the serializer does with enums.
impl Serialize for Abstraction {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// The `agentSetAbstraction` action: `{type, abstraction}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "crate::parse::RawAgentSetAbstraction")]
pub struct AgentSetAbstraction {
    #[serde(rename = "type")]
    kind: AgentSetAbstractionTag,
    abstraction: Abstraction,
}

impl AgentSetAbstraction {
    /// Switches the account to `abstraction`.
    #[must_use]
    pub fn new(abstraction: Abstraction) -> Self {
        Self {
            kind: AgentSetAbstractionTag,
            abstraction,
        }
    }

    /// The mode being set.
    #[must_use]
    pub fn abstraction(&self) -> Abstraction {
        self.abstraction
    }
}
