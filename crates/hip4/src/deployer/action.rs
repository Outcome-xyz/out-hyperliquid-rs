//! The HIP-4 deployer actions, as wire types.
//!
//! **Every field order in this file is the wire order.** `rmp_serde::to_vec_named` emits
//! struct fields in declaration order and the signature covers those bytes, so reordering a
//! field here is a breaking protocol change, not a refactor. The parity vectors in
//! `tests/parity.rs` pin all of it.

use alloy_primitives::Address;
use outcome_hyperliquid::signing::LowerAddress;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de, ser::SerializeMap};

use crate::deployer::{Decimal, Error, Venue};

/// Deployer fee scale lower bound.
pub const FEE_SCALE_MIN: f64 = 0.0;
/// Deployer fee scale upper bound.
pub const FEE_SCALE_MAX: f64 = 10.0;
/// Named outcomes a single question may carry, per the deployer actions reference.
pub const MAX_QUESTION_OUTCOMES: usize = 100;

/// A deployer fee scale, `0` to `10`.
///
/// # Errors
///
/// Returns [`Error::Decimal`] or [`Error::DecimalRange`] for a malformed or out-of-range value.
pub fn fee_scale(value: &str) -> Result<Decimal, Error> {
    Decimal::bounded(value, FEE_SCALE_MIN, FEE_SCALE_MAX, "fee scale")
}

/// A settlement fraction, `0` to `1`.
///
/// # Errors
///
/// Returns [`Error::Decimal`] or [`Error::DecimalRange`] for a malformed or out-of-range value.
pub fn settle_fraction(value: &str) -> Result<Decimal, Error> {
    Decimal::bounded(value, 0.0, 1.0, "settle fraction")
}

/// The literal `"outcomeDeploy"` action tag.
///
/// A marker rather than a `&'static str` field so the tag round-trips: reading back an
/// action whose tag says something else fails, instead of being silently relabelled as this
/// one. In a propose-review-sign flow the stored record is the only evidence of what was
/// approved, so it has to be read strictly.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OutcomeDeployTag;

/// The literal `"activateOutcomeDeployer"` action tag. See [`OutcomeDeployTag`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ActivateDeployerTag;

macro_rules! wire_tag {
    ($tag:ty, $literal:literal) => {
        impl $tag {
            /// The tag as it appears on the wire.
            pub const LITERAL: &'static str = $literal;
        }

        impl Serialize for $tag {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str($literal)
            }
        }

        impl<'de> Deserialize<'de> for $tag {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let raw = String::deserialize(deserializer)?;
                if raw == $literal {
                    Ok(Self)
                } else {
                    Err(de::Error::invalid_value(
                        de::Unexpected::Str(&raw),
                        &$literal,
                    ))
                }
            }
        }
    };
}

wire_tag!(OutcomeDeployTag, "outcomeDeploy");
wire_tag!(ActivateDeployerTag, "activateOutcomeDeployer");

/// A settlement's `details`, which the exchange requires to be empty.
///
/// Carries no value: it exists so the field cannot be set, and so a stored settlement with a
/// non-empty `details` is refused on the way back in rather than signed and rejected.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EmptyDetails;

impl Serialize for EmptyDetails {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str("")
    }
}

impl<'de> Deserialize<'de> for EmptyDetails {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        if raw.is_empty() {
            Ok(Self)
        } else {
            Err(de::Error::invalid_value(
                de::Unexpected::Str(&raw),
                &"an empty string",
            ))
        }
    }
}

/// An instantiation of a template: its id plus one value per declared keyword.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateInstance {
    /// Registry template id, for example `binaryPrice4`.
    pub id: String,
    /// `[keyword, value]` pairs, sorted lexicographically by keyword.
    pub keyword_to_value: Vec<(String, String)>,
    /// Present on the instance that carries the fee, absent on named outcomes, which
    /// inherit their question's. Absence is part of the wire shape, not a default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deployer_fee_scale: Option<Decimal>,
}

impl TemplateInstance {
    /// Builds an instance carrying a fee scale, sorting the keywords as the exchange requires.
    ///
    /// # Errors
    ///
    /// Returns [`Error::TemplateId`] for an empty id.
    pub fn new(
        id: impl Into<String>,
        keywords: impl IntoIterator<Item = (String, String)>,
        deployer_fee_scale: Decimal,
    ) -> Result<Self, Error> {
        Self::build(id, keywords, Some(deployer_fee_scale))
    }

    /// Builds a named-outcome instance, which carries no fee scale of its own.
    ///
    /// # Errors
    ///
    /// Returns [`Error::TemplateId`] for an empty id.
    pub fn named(
        id: impl Into<String>,
        keywords: impl IntoIterator<Item = (String, String)>,
    ) -> Result<Self, Error> {
        Self::build(id, keywords, None)
    }

    fn build(
        id: impl Into<String>,
        keywords: impl IntoIterator<Item = (String, String)>,
        deployer_fee_scale: Option<Decimal>,
    ) -> Result<Self, Error> {
        let id = id.into();
        if id.is_empty() {
            return Err(Error::TemplateId);
        }
        let mut keyword_to_value: Vec<(String, String)> = keywords.into_iter().collect();
        // Sorted on construction: the exchange refuses unsorted input, and because the
        // signature covers the encoding, sorting after signing corrupts the request.
        keyword_to_value.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(Self {
            id,
            keyword_to_value,
            deployer_fee_scale,
        })
    }
}

/// The live outcome fields a settlement has to echo back verbatim.
#[derive(Debug, Clone)]
pub struct SettleableOutcome {
    /// The outcome index.
    pub outcome: u64,
    /// The outcome's own name.
    pub name: String,
    /// The outcome's own description.
    pub description: String,
    /// The outcome's own side names, in order. Settlement needs exactly two.
    pub side_names: Vec<String>,
}

/// How one outcome settles.
///
/// `settle_fraction` is the share paid to the first side: `1` pays side 0 in full, `0` pays
/// side 1, and a value between splits the pool. Only a standalone outcome may split;
/// question outcomes settle to exactly `0` or `1`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutcomeSettlement {
    /// The outcome index being settled.
    pub outcome: u64,
    /// The share paid to the first side.
    pub settle_fraction: Decimal,
    /// Always empty: the exchange refuses anything else. Not settable, by design.
    details: EmptyDetails,
    /// The outcome's name and description, echoed verbatim.
    pub name_and_description: [String; 2],
    /// The outcome's side names, echoed verbatim.
    pub side_names: [String; 2],
}

impl OutcomeSettlement {
    /// Builds a settlement for one outcome.
    ///
    /// # Errors
    ///
    /// Returns [`Error::SideCount`] unless the outcome has exactly two sides.
    pub fn new(outcome: &SettleableOutcome, settle_fraction: Decimal) -> Result<Self, Error> {
        let [side_a, side_b] = match outcome.side_names.as_slice() {
            [a, b] => [a.clone(), b.clone()],
            other => {
                return Err(Error::SideCount {
                    outcome: outcome.outcome,
                    found: other.len(),
                });
            }
        };
        Ok(Self {
            outcome: outcome.outcome,
            settle_fraction,
            details: EmptyDetails,
            name_and_description: [outcome.name.clone(), outcome.description.clone()],
            side_names: [side_a, side_b],
        })
    }
}

/// A question and the named outcomes to create alongside it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterQuestion {
    /// The container template instance, which carries the fee scale.
    pub question_template_instance: TemplateInstance,
    /// The named outcomes, in display order. **Not** sorted, unlike keyword values.
    pub named_outcome_template_instances: Vec<TemplateInstance>,
}

/// One named outcome to attach to a live question.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterAndAssociateNamedOutcome {
    /// A live question of this venue, deployed from a template.
    pub question: u64,
    /// A question-outcome template whose parent is the question's template.
    pub named_outcome_template_instance: TemplateInstance,
}

/// Every unsettled named outcome of a question, settled at once.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettleQuestion {
    /// The question index.
    pub question: u64,
    /// One settlement per outcome still unsettled.
    pub outcome_settlements: Vec<OutcomeSettlement>,
    /// The question's name and description, echoed verbatim.
    pub name_and_description: [String; 2],
}

impl SettleQuestion {
    pub(crate) fn validate(&self) -> Result<(), Error> {
        let mut outcomes = std::collections::HashSet::new();
        let mut winners = 0;
        for settlement in &self.outcome_settlements {
            let outcome = settlement.outcome;
            if !outcomes.insert(outcome) {
                return Err(Error::DuplicateSettlement { outcome });
            }
            match settlement.settle_fraction.as_str() {
                "0" => (),
                "1" => winners += 1,
                _ => return Err(Error::NonBinarySettlement { outcome }),
            }
        }
        if winners != 1 {
            return Err(Error::SettlementWinnerCount { winners });
        }
        Ok(())
    }
}

/// An operation a sub-deployer may be granted.
///
/// `SettleQuestion` authorises the `settleQuestion2` action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SubDeployerVariant {
    /// Register standalone outcomes.
    RegisterStandaloneOutcomeFromTemplate,
    /// Register questions.
    RegisterQuestionFromTemplate,
    /// Attach named outcomes to live questions.
    RegisterAndAssociateNamedOutcomeFromTemplate,
    /// Settle standalone outcomes.
    SettleOutcome,
    /// Settle questions, via `settleQuestion2`.
    SettleQuestion,
}

impl SubDeployerVariant {
    /// The name `outcomeMeta` publishes for this grant under `subDeployers`.
    #[must_use]
    pub const fn published_name(self) -> &'static str {
        match self {
            Self::RegisterStandaloneOutcomeFromTemplate => "registerStandaloneOutcomeFromTemplate",
            Self::RegisterQuestionFromTemplate => "registerQuestionFromTemplate",
            Self::RegisterAndAssociateNamedOutcomeFromTemplate => {
                "registerAndAssociateNamedOutcomeFromTemplate"
            }
            Self::SettleOutcome => "settleOutcome",
            Self::SettleQuestion => "settleQuestion",
        }
    }
}

/// One sub-deployer grant or revocation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubDeployerEntry {
    /// The operation being granted or revoked.
    pub variant: SubDeployerVariant,
    /// The user the grant applies to.
    pub user: LowerAddress,
    /// `true` grants, `false` revokes.
    pub allowed: bool,
}

impl SubDeployerEntry {
    /// Grants `user` the right to send `variant` on the deployer's behalf.
    #[must_use]
    pub fn grant(variant: SubDeployerVariant, user: Address) -> Self {
        Self {
            variant,
            user: LowerAddress(user),
            allowed: true,
        }
    }

    /// Revokes `user`'s right to send `variant`.
    #[must_use]
    pub fn revoke(variant: SubDeployerVariant, user: Address) -> Self {
        Self {
            variant,
            user: LowerAddress(user),
            allowed: false,
        }
    }
}

/// The operation an [`OutcomeDeploy`] carries.
///
/// Serialises as a single-entry map keyed by the variant name, which is what sits under
/// `operation`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Operation {
    /// Deploy a single two-sided market from a standalone template.
    RegisterStandaloneOutcomeFromTemplate(TemplateInstance),
    /// Deploy a question and its named outcomes in one action.
    RegisterQuestionFromTemplate(RegisterQuestion),
    /// Add one named outcome to a live question.
    RegisterAndAssociateNamedOutcomeFromTemplate(RegisterAndAssociateNamedOutcome),
    /// Settle one standalone outcome.
    SettleOutcome(OutcomeSettlement),
    /// Settle every remaining outcome of a question. Replaces the discontinued
    /// `settleQuestion`.
    SettleQuestion2(SettleQuestion),
    /// Grant or revoke sub-deployer permissions. A bare list, with no venue of its own.
    SetSubDeployers(Vec<SubDeployerEntry>),
}

impl Operation {
    /// The operation's key under `operation` on the wire.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::RegisterStandaloneOutcomeFromTemplate(_) => {
                "registerStandaloneOutcomeFromTemplate"
            }
            Self::RegisterQuestionFromTemplate(_) => "registerQuestionFromTemplate",
            Self::RegisterAndAssociateNamedOutcomeFromTemplate(_) => {
                "registerAndAssociateNamedOutcomeFromTemplate"
            }
            Self::SettleOutcome(_) => "settleOutcome",
            Self::SettleQuestion2(_) => "settleQuestion2",
            Self::SetSubDeployers(_) => "setSubDeployers",
        }
    }

    /// The grant a sub-deployer needs to send this operation. `None` for
    /// `setSubDeployers`, which only the deployer itself may send.
    #[must_use]
    pub const fn required_grant(&self) -> Option<SubDeployerVariant> {
        match self {
            Self::RegisterStandaloneOutcomeFromTemplate(_) => {
                Some(SubDeployerVariant::RegisterStandaloneOutcomeFromTemplate)
            }
            Self::RegisterQuestionFromTemplate(_) => {
                Some(SubDeployerVariant::RegisterQuestionFromTemplate)
            }
            Self::RegisterAndAssociateNamedOutcomeFromTemplate(_) => {
                Some(SubDeployerVariant::RegisterAndAssociateNamedOutcomeFromTemplate)
            }
            Self::SettleOutcome(_) => Some(SubDeployerVariant::SettleOutcome),
            Self::SettleQuestion2(_) => Some(SubDeployerVariant::SettleQuestion),
            Self::SetSubDeployers(_) => None,
        }
    }
}

/// Every deploy and settle action: the venue at the top level, one operation underneath.
///
/// Wire order is `type, venue, operation`. Confirmed against the published HIP-4 deployer
/// actions reference; note that [`DeployerActivation`] carries neither wrapper.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutcomeDeploy {
    #[serde(rename = "type")]
    kind: OutcomeDeployTag,
    /// The deployer's venue. A sub-deployer passes the venue it acts for.
    pub venue: Venue,
    /// The operation.
    pub operation: Operation,
}

impl OutcomeDeploy {
    /// Wraps an operation in the `outcomeDeploy` envelope.
    #[must_use]
    pub fn new(venue: Venue, operation: Operation) -> Self {
        Self {
            kind: OutcomeDeployTag,
            venue,
            operation,
        }
    }

    /// Registers a standalone two-sided outcome from a registry template.
    ///
    /// # Errors
    ///
    /// Returns [`Error::TemplateId`] for an empty template id.
    pub fn register_standalone_outcome(
        venue: Venue,
        template_id: impl Into<String>,
        keywords: impl IntoIterator<Item = (String, String)>,
        deployer_fee_scale: Decimal,
    ) -> Result<Self, Error> {
        Ok(Self::new(
            venue,
            Operation::RegisterStandaloneOutcomeFromTemplate(TemplateInstance::new(
                template_id,
                keywords,
                deployer_fee_scale,
            )?),
        ))
    }

    /// Registers a question and its named outcomes in one action.
    ///
    /// The protocol creates a fallback outcome alongside them.
    ///
    /// # Errors
    ///
    /// Returns [`Error::QuestionOutcomeCount`] for an empty list or more than
    /// [`MAX_QUESTION_OUTCOMES`].
    pub fn register_question(
        venue: Venue,
        question: TemplateInstance,
        named_outcomes: Vec<TemplateInstance>,
    ) -> Result<Self, Error> {
        if named_outcomes.is_empty() || named_outcomes.len() > MAX_QUESTION_OUTCOMES {
            return Err(Error::QuestionOutcomeCount {
                found: named_outcomes.len(),
            });
        }
        Ok(Self::new(
            venue,
            Operation::RegisterQuestionFromTemplate(RegisterQuestion {
                question_template_instance: question,
                named_outcome_template_instances: named_outcomes,
            }),
        ))
    }

    /// Adds one named outcome to a live question.
    ///
    /// It inherits the question's fee scale, and holders of the fallback's Yes receive an
    /// equal balance of the new outcome's Yes, so existing "other" positions keep meaning.
    #[must_use]
    pub fn register_and_associate_named_outcome(
        venue: Venue,
        question: u64,
        named_outcome: TemplateInstance,
    ) -> Self {
        Self::new(
            venue,
            Operation::RegisterAndAssociateNamedOutcomeFromTemplate(
                RegisterAndAssociateNamedOutcome {
                    question,
                    named_outcome_template_instance: named_outcome,
                },
            ),
        )
    }

    /// Settles one standalone outcome.
    ///
    /// # Errors
    ///
    /// Returns [`Error::SideCount`] unless the outcome has exactly two sides.
    pub fn settle_outcome(
        venue: Venue,
        outcome: &SettleableOutcome,
        fraction: Decimal,
    ) -> Result<Self, Error> {
        Ok(Self::new(
            venue,
            Operation::SettleOutcome(OutcomeSettlement::new(outcome, fraction)?),
        ))
    }

    /// Grants or revokes sub-deployer permissions.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NoSubDeployerEntries`] for an empty list.
    pub fn set_sub_deployers(venue: Venue, entries: Vec<SubDeployerEntry>) -> Result<Self, Error> {
        if entries.is_empty() {
            return Err(Error::NoSubDeployerEntries);
        }
        Ok(Self::new(venue, Operation::SetSubDeployers(entries)))
    }
}

impl OutcomeDeploy {
    /// Re-checks the constraints that reading an action back cannot verify on its own.
    ///
    /// Deserialization validates every value it can judge in isolation: the venue, and that
    /// each decimal is canonical so it re-serialises to the bytes it was stored as. Some
    /// checks are outside its reach, because they depend on which field a value sits in or
    /// on more than one field at once.
    ///
    /// - A fee scale is a decimal in `[0, 10]` and a settlement fraction one in `[0, 1]`;
    ///   a bare [`Decimal`] carries no range.
    /// - Keyword pairs must be sorted. Reading does not re-sort them, deliberately: the
    ///   point of reading an action back is to reproduce the exact bytes that were
    ///   reviewed, and quietly reordering them would defeat that.
    /// - A question carries 1 to [`MAX_QUESTION_OUTCOMES`] named outcomes.
    ///
    /// - A question settlement must contain distinct outcomes and exactly one winner.
    ///   Confirm coverage of the remaining outcomes against current question metadata.
    ///
    /// Call this after loading an action and before signing it. A freshly built action
    /// always passes; it is loaded ones that are worth checking.
    ///
    /// # Errors
    ///
    /// Returns the first problem found, as the matching [`Error`] variant.
    pub fn revalidate(&self) -> Result<(), Error> {
        match &self.operation {
            Operation::RegisterStandaloneOutcomeFromTemplate(instance) => check_instance(instance),
            Operation::RegisterQuestionFromTemplate(question) => {
                check_instance(&question.question_template_instance)?;
                let found = question.named_outcome_template_instances.len();
                if found == 0 || found > MAX_QUESTION_OUTCOMES {
                    return Err(Error::QuestionOutcomeCount { found });
                }
                question
                    .named_outcome_template_instances
                    .iter()
                    .try_for_each(check_instance)
            }
            Operation::RegisterAndAssociateNamedOutcomeFromTemplate(associate) => {
                check_instance(&associate.named_outcome_template_instance)
            }
            Operation::SettleOutcome(settlement) => check_settlement(settlement),
            Operation::SettleQuestion2(settle) => settle.validate(),
            Operation::SetSubDeployers(entries) => {
                if entries.is_empty() {
                    return Err(Error::NoSubDeployerEntries);
                }
                Ok(())
            }
        }
    }
}

/// Keywords sorted, and the fee scale in range if one is carried.
fn check_instance(instance: &TemplateInstance) -> Result<(), Error> {
    if instance.id.is_empty() {
        return Err(Error::TemplateId);
    }
    if !instance
        .keyword_to_value
        .windows(2)
        .all(|pair| pair[0].0 <= pair[1].0)
    {
        return Err(Error::KeywordsUnsorted {
            id: instance.id.clone(),
        });
    }
    match &instance.deployer_fee_scale {
        Some(scale) => fee_scale(scale.as_str()).map(|_| ()),
        None => Ok(()),
    }
}

/// The fraction in `[0, 1]`.
fn check_settlement(settlement: &OutcomeSettlement) -> Result<(), Error> {
    settle_fraction(settlement.settle_fraction.as_str()).map(|_| ())
}

/// The venue name an activation claims.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutcomeVenue {
    /// The venue being claimed.
    pub venue_name: Venue,
}

/// Claim a venue, or give it up for good.
///
/// Unlike [`OutcomeDeploy`] this carries neither a `venue` field nor an `operation` wrapper:
/// the wire form is `{"type":"activateOutcomeDeployer","activate":{"venueName":…}}` or
/// `{"type":"activateOutcomeDeployer","deactivate":null}`.
///
/// Both directions are one-way doors. Activation commits the stake for the minimum staking
/// period (183 days) and requires Standard account abstraction; deactivation needs that
/// period elapsed and no active outcomes, is permanent, and the venue name stays reserved
/// either way.
#[derive(Debug, Clone)]
pub enum DeployerActivation {
    /// Claim a venue and become an active outcome deployer.
    Activate(Venue),
    /// Deactivate, permanently. The account can never activate again.
    Deactivate,
}

impl Serialize for DeployerActivation {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // Written by hand rather than with `#[serde(flatten)]`: flatten serialises through a
        // map of unknown length, which `MessagePack` cannot encode. Two entries, in wire order.
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry("type", "activateOutcomeDeployer")?;
        match self {
            Self::Activate(venue) => map.serialize_entry(
                "activate",
                &OutcomeVenue {
                    venue_name: venue.clone(),
                },
            )?,
            // Null, not an empty map: the exchange hashes it as nil.
            Self::Deactivate => map.serialize_entry("deactivate", &())?,
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for DeployerActivation {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        /// The wire form, read as an ordinary record so the tag is checked like any field.
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Wire {
            #[serde(rename = "type")]
            _kind: ActivateDeployerTag,
            activate: Option<OutcomeVenue>,
            // Deactivation is a *present* field holding null. A plain `Option` cannot tell
            // that from an absent field, and the two mean different actions, so the custom
            // reader maps "present and null" to `Some(())`.
            #[serde(default, deserialize_with = "present_null")]
            deactivate: Option<()>,
        }

        fn present_null<'de, D: Deserializer<'de>>(d: D) -> Result<Option<()>, D::Error> {
            Option::<()>::deserialize(d).map(|_| Some(()))
        }

        let wire = Wire::deserialize(deserializer)?;
        match (wire.activate, wire.deactivate) {
            (Some(venue), None) => Ok(Self::Activate(venue.venue_name)),
            (None, Some(())) => Ok(Self::Deactivate),
            (Some(_), Some(())) => Err(de::Error::custom(
                "an activation carries either `activate` or `deactivate`, not both",
            )),
            (None, None) => Err(de::Error::missing_field("activate")),
        }
    }
}
