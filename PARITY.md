# TypeScript SDK parity

How this SDK compares with [`@outcome.xyz/hip4`](https://github.com/Outcome-xyz/hip4), and how that is checked.

**Baseline:** `@outcome.xyz/hip4` 1.4.0 at [`2b08a86`](https://github.com/Outcome-xyz/hip4/tree/2b08a86c1c84cedb609056e0a38925f46b2be0f5). TypeScript baseline reviewed 3 December 2026.

Parity is tracked at three levels:

1. **Implemented**: Rust offers the operation.
2. **Verified offline**: Rust reproduces the reference output, meaning the TypeScript SDK's actions, hashes and results, or the official Python SDK's signing vectors.
3. **Verified on testnet**: exercised against the live exchange.

Offline fixtures check wire and signing parity for specific inputs. The testnet column records the workflows actually exercised against the exchange.

## Workflows

| Area | In Rust | Verified offline | Verified on testnet |
| --- | --- | --- | --- |
| Limit and market orders | GTC, IOC, post-only; whole or decimal shares; protected buy/sell; native market orders; minimum-notional checks; status and cancel by client ID | TS fixtures for GTC partial fill, IOC, post-only, market buy/sell, unmatched rejection, uncertain writes | GTC partial fill (13 of 20 at 0.51), cancel, fees and balances; IOC (14 of 20, no remainder); post-only rejected when crossing, rested and canceled otherwise |
| Batches and order management | Mixed limit/market batches, batch cancel by exchange ID, single and batch modify, scheduled cancel-all | Per-entry statuses, bare acknowledgements, uncertain submissions, mixed-validity batches | Single modify (21 @ 0.49 → 22 @ 0.47); batch place and cancel with mixed results. **Pending:** batch modify, mixed market/limit batch, scheduled cancel |
| Builder fees | Owner-wallet approval and revocation, ceiling and approved-builder reads, per-order overrides, splits | Approval digest, defaults, overrides, split batches | **Pending:** fee charged on a fill, split attribution |
| Share conversions | Split, merge outcome, merge question, negate; exact or maximum amounts | Six TS action and signing vectors | **Pending** |
| Discovery and market data | Metadata, templates, settlements, books, trades; event catalog with search, categories and pagination; two-sided prices; candles; live outcome and perp charts; asset contexts; catalog updates; WebSocket reconnect | TS fixtures for events, prices, candle requests and subscription channels; reconnect replay; catalog update payloads | Public reads |
| Accounts | Spot balances, open orders across venues, fills, 30-day outcome activity, non-funding ledger, marked positions, ten-second polling | TS replay on fixed and testnet snapshots | Read-only account example |
| Deployer | Activation, registration, settlement, sub-deployers, multisig digests | Python SDK vectors; loopback submission | **Pending:** live deployment and settlement |
| Rewards | Programme totals and periods | Read fixtures | — |

## Not yet in Rust

- **Wallet and funding:** client submission for agent approvals and referrer changes, USD and spot transfers, withdrawals, EVM bridging, HYPE and USDH swaps. The offline API builds agent approvals and referrer actions.
- **Account state:** perp clearinghouse, fees, role, referrals, delegations, extra agents, multisig signers, user WebSocket events.
- **Deployer operations:** staking, multisig submission, conversion to a multisig user, setting abstraction, deployer status, settlement queue and suggestions, agent expiry helpers, fee-split helpers.
- **Market helpers:** market classification (price binary, price bucket, multi-outcome), description parsing, tick size and minimum-share helpers, trade cost and potential return.
- **Rewards:** wallet summaries and leaderboard.

## Deliberate differences

- **Client order IDs are required.** The TS high-level order omits them. Rust needs one to find an order after an uncertain write.
- **Partial fills are reported as partial.** TS labels a partial execution `filled`. Rust compares it with the requested size.
- **Clearing a scheduled cancel omits `time`.** TS sends `time: null`. Rust follows the [exchange API](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/exchange-endpoint#schedule-cancel-dead-mans-switch) and the official Python SDK.
- **Decimal arithmetic is exact.** At some boundaries, TS floating-point subtraction raises the minimum order size by one share.
- **A missing midpoint stays optional** in prices. It is valued at zero in positions, as in TS.
- **New orders include the Outcome builder at zero fee on both networks.** The TypeScript adapter omits the builder when none is configured. Use `ExchangeClient::with_builder_fee(None)` to reproduce that wire format. Offline order builders take an explicit builder argument.
- **Sub-builder shares are raw units.** Rust takes 0.001% units only, with no `sharePercent`. The `actions` module exports both limits (five entries, 100,000 total).
- **Networks are explicit.** Rust clients take a network or URL. The TS adapter defaults to testnet.
- **The runtime model differs.** Typed info reads and deployer submissions support async HTTP, retail trading uses blocking HTTP, WebSocket is async, and price feeds are pull-driven. Perp charts show gaps rather than synthetic bars. Browser wallet prompts have no Rust equivalent.

## Checking parity

```sh
just parity::hip4-check               # mobile action and price vectors vs the pinned TypeScript package
just parity::python-check             # signing vectors vs the Python SDK
TS_SDK=../hip4 just parity::ts-check  # TS fixtures vs a hip4 checkout with dependencies installed
just test                             # Rust against all committed fixtures
```

[Shared signing fixtures](crates/hip/tests/parity) and [HIP-4 fixtures](crates/hip4/tests/parity) sit beside their generators.

To replay a live snapshot, pass captured `outcomeMeta` and `outcomeTemplates` responses to `generate-events.cjs`, then point `HIP4_EVENT_FIXTURE` at the output. For accounts, pass a JSON snapshot with `meta`, `templates`, `mids`, `balances` and `fills` to `generate-portfolio.cjs`, then use `HIP4_PORTFOLIO_FIXTURE`.

When bumping the baseline:

1. Update the commit above.
2. Set `TS_SDK` to the checkout at the new baseline and run `just parity::ts-check`. If the pinned mobile reference package changes too, update its lockfile and run `just parity::hip4-check`.
3. List the exports of both TS entry points (`src/index.ts`, `src/types/index.ts`) and the public class methods.
4. Update the inventory below.

## Export inventory

Every public TS name, mapped to its Rust equivalent. **Partial** means Rust covers part of the shape, workflow or configuration.

<details>
<summary>Exports by module</summary>

| TS defining module | Status | Public names | Rust surface |
| --- | --- | --- | --- |
| `adapter/factory.ts` | Partial | `CreateHIP4AdapterConfig`, `createHIP4Adapter` | [`crates/hip4/src/lib.rs`](crates/hip4/src/lib.rs) |
| `adapter/hyperliquid/agent-wallet.ts` | Partial | `getBuilderFeeApprovalTypedData` | Wallet signing digest |
| `adapter/hyperliquid/agent-wallet.ts` | Implemented | `submitBuilderFeeApproval` | Verified owner-wallet submission |
| `adapter/hyperliquid/agent-wallet.ts` | Partial | `getAgentApprovalTypedData` | `actions::ApproveAgent` builds the action and EIP-712 digest |
| `adapter/hyperliquid/agent-wallet.ts` | Missing | `submitAgentApproval` | — |
| `adapter/hyperliquid/auth.ts` | Partial | `HIP4Auth` | [`crates/hip/src/signing`](crates/hip/src/signing), [`crates/hip4/src/exchange.rs`](crates/hip4/src/exchange.rs) |
| `adapter/hyperliquid/client.ts` | Implemented | `sideCoin` | [`crates/hip4/src/market_data.rs`](crates/hip4/src/market_data.rs), [`crates/hip4/src/trading.rs`](crates/hip4/src/trading.rs), [`crates/hip4/src/read.rs`](crates/hip4/src/read.rs) |
| `adapter/hyperliquid/client.ts` | Missing | `isUsdClassTransferRequired`, `outcomeCoin`, `parseOutcomeCoin`, `parseSideCoin` | — |
| `adapter/hyperliquid/client.ts` | Partial | `ALL_DEXS`, `HIP4Client`, `HIP4ClientConfig`, `HIP4ConnectionEvent`, `HLApiError`, `sideAssetId` | [`crates/hip4/src/market_data.rs`](crates/hip4/src/market_data.rs), [`crates/hip4/src/trading.rs`](crates/hip4/src/trading.rs), [`crates/hip4/src/read.rs`](crates/hip4/src/read.rs) |
| `adapter/hyperliquid/core-evm-system-address.ts` | Missing | `HYPE_CORE_EVM_SYSTEM_ADDRESS`, `MAX_CORE_EVM_TOKEN_INDEX`, `deriveCoreEvmSystemAddress` | — |
| `adapter/hyperliquid/core-to-evm-fees.ts` | Missing | `CORE_TO_EVM_GAS_LIMIT`, `CoreToEvmFeeBreakdown`, `CoreToEvmFeeInputs`, `estimateCoreToEvmFee`, `medianBaseFeeWei` | — |
| `adapter/hyperliquid/events.ts` | Partial | `HIP4EventAdapter` | [`crates/hip4/src/events.rs`](crates/hip4/src/events.rs) |
| `adapter/hyperliquid/hype-spot-mark-px.ts` | Missing | `HYPE_USDC_SPOT_INDEX_MAINNET`, `HYPE_USDC_SPOT_INDEX_TESTNET`, `HYPE_USDC_SPOT_PAIR_MAINNET`, `HYPE_USDC_SPOT_PAIR_TESTNET`, `SelectHypeSpotMarkPxOptions`, `SpotMetaShape`, `findHypeUsdcSpotPairCoin`, `selectHypeSpotMarkPx` | — |
| `adapter/hyperliquid/market-classification.ts` | Missing | `QuestionIndex`, `buildQuestionIndex`, `classifyAllOutcomes`, `classifyOutcome`, `getPriceBucketBounds` | — |
| `adapter/hyperliquid/market-discovery.ts` | Missing | `ParsedDescription`, `ParsedPriceBucketDescription`, `PriceBinaryMarket`, `discoverPriceBinaryMarkets`, `formatMarketLabel`, `parseDescription`, `parsePriceBucketDescription`, `periodMinutes`, `timeToExpiry` | — |
| `adapter/hyperliquid/pricing.ts` | Missing | `MIN_NOTIONAL`, `computeTickSize`, `formatPrice`, `getMinShares`, `roundToTick` | — |
| `adapter/hyperliquid/pricing.ts` | Partial | `formatOutcomePrice`, `stripZeros` | [`crates/hip4/src/actions/price.rs`](crates/hip4/src/actions/price.rs) |
| `adapter/hyperliquid/signing.ts` | Implemented | `createL1ActionHash` | [`crates/hip/src/signing`](crates/hip/src/signing) |
| `adapter/hyperliquid/signing.ts` | Partial | `AGENT_DOMAIN`, `AGENT_TYPES`, `bytesToHex` | [`crates/hip/src/signing`](crates/hip/src/signing) |
| `adapter/hyperliquid/sub-builders.ts` | Implemented | `MAX_SUB_BUILDERS`, `SUB_BUILDER_SHARE_TOTAL` | Public constants in `outcome_hip4::actions` |
| `adapter/hyperliquid/trading.ts` | Implemented | `MergeOutcomeParams`, `MergeQuestionParams`, `NegateOutcomeParams`, `SplitOutcomeParams` | `ShareConversion`, `MergeAmount` |
| `adapter/hyperliquid/trading.ts` | Partial | `HIP4TradingAdapter`, `TradingAdapterConfig`, `formatPredictionPrice` | [`crates/hip4/src/trading.rs`](crates/hip4/src/trading.rs) |
| `adapter/hyperliquid/types.ts` | Implemented | `HLMergeOutcomeAction`, `HLMergeQuestionAction`, `HLNegateOutcomeAction`, `HLSplitOutcomeAction`, `HLUserOutcomeAction` | Signed share conversions |
| `adapter/hyperliquid/types.ts` | Implemented | `HLLedgerDelta`, `HLLedgerUpdate` | Timestamp, transaction hash and extensible delta fields |
| `adapter/hyperliquid/types.ts` | Partial | `HLCandle`, `HLWsActivePerpAssetCtxData`, `HLWsActiveSpotAssetCtxData`, `HLWsAllMidsData`, `HLWsOutcomeMetaSideSpec`, `HLWsOutcomeMetaUpdate`, `HLWsOutcomeMetaUpdates`, `HLWsOutcomeSpec`, `HLWsQuestionSpec`, `HLWsSpotAssetCtxItem`, `HLWsSpotAssetCtxsData` | Typed candles, mids, contexts and catalog change payloads |
| `adapter/hyperliquid/types.ts` | Missing | `HLClearinghouseState`, `HLDelegatorSummary`, `HLExtraAgent`, `HLMultiSigSigners`, `HLReferralState`, `HLUserFees`, `HLUserRoleResponse`, `HLWebData3`, `HLWsBboData`, `HLWsClearinghouseStateEvent`, `HLWsOpenOrdersEvent`, `HLWsSpotStateEvent`, `HLWsUserFillsEvent` | — |
| `adapter/hyperliquid/types.ts` | Partial | `HLUserAbstraction` | `read::AbstractionMode` preserves unrecognized modes |
| `adapter/hyperliquid/types.ts` | Partial | `HLScheduleCancelAction` | Built untyped by `ExchangeClient::schedule_cancel` |
| `adapter/hyperliquid/types.ts` | Partial | `HIP4Signer`, `HLCancelResponse`, `HLCancelStatus`, `HLDeployerEntry`, `HLFill`, `HLFrontendOrder`, `HLKeywordHint`, `HLOutcome`, `HLOutcomeMeta`, `HLOutcomeTemplate`, `HLQuestion`, `HLSettledOutcome`, `HLSignature`, `HLSpotClearinghouseState`, `HLTemplateRole`, `HLTemplateRoleKind`, `HLWsL2BookData`, `HLWsTradesEvent`, `normalizeSignature`, `splitHexSignature` | [`crates/hip4/src/`](crates/hip4/src/), [`crates/hip/src/`](crates/hip/src/) |
| `adapter/hyperliquid/wallet.ts` | Missing | `HIP4WalletAdapter`, `SpotSendParams`, `USDC_HL_TOKEN_MAINNET`, `USDC_HL_TOKEN_TESTNET`, `USDH_ASSET_ID`, `USDH_ASSET_ID_MAINNET`, `USDH_ASSET_ID_TESTNET`, `USDH_CORE_DECIMALS`, `USDH_EVM_ADDRESS_MAINNET`, `USDH_EVM_ADDRESS_TESTNET`, `USDH_EVM_DECIMALS`, `USDH_HL_TOKEN_MAINNET`, `USDH_HL_TOKEN_TESTNET`, `USDH_SPOT_INDEX_MAINNET`, `USDH_SPOT_INDEX_TESTNET`, `USDH_SPOT_PAIR`, `USDH_SPOT_PAIR_MAINNET`, `USDH_SPOT_PAIR_TESTNET`, `USDH_TOKEN_HASH_MAINNET`, `USDH_TOKEN_HASH_TESTNET`, `USDH_TOKEN_INDEX_MAINNET`, `USDH_TOKEN_INDEX_TESTNET`, `UsdClassTransferParams`, `UsdSendParams`, `WithdrawParams` | — |
| `adapter/types.ts` | Missing | `PredictionWalletAdapter`, `WalletActionResult` | — |
| `adapter/types.ts` | Partial | `PredictionAccountAdapter`, `PredictionAuthAdapter`, `PredictionEventAdapter`, `PredictionMarketDataAdapter`, `PredictionTradingAdapter`, `PredictionsAdapter`, `Unsubscribe` | [`crates/hip4/src/`](crates/hip4/src/) |
| `deployer/actions.ts` | Implemented | `buildActivateDeployerAction`, `buildDeactivateDeployerAction`, `buildOutcomeSettlement`, `buildRegisterAndAssociateNamedOutcomeAction`, `buildRegisterQuestionAction`, `buildRegisterStandaloneOutcomeAction`, `buildSetSubDeployersAction`, `buildSettleOutcomeAction`, `buildSettleQuestionAction`, `lowerAddress`, `normalizeFeeScale`, `normalizeSettleFraction` | [`crates/hip4/src/deployer`](crates/hip4/src/deployer), [`crates/hip/src/signing`](crates/hip/src/signing) |
| `deployer/actions.ts` | Implemented | `buildApproveAgentAction`, `nextNonce`, `signatureChainId` | `actions::ApproveAgent::new`, `NonceCounter::next`, `Chain::signature_chain_id` |
| `deployer/actions.ts` | Partial | `ApproveAgentParams` | Constructor arguments with an explicit agent name |
| `deployer/actions.ts` | Missing | `ConvertToMultiSigUserParams`, `HYPE_WEI_DECIMALS`, `buildCDepositAction`, `buildCWithdrawAction`, `buildConvertToMultiSigUserAction`, `buildTokenDelegateAction`, `buildUserSetAbstractionAction`, `hypeToWei`, `userSignedEnvelope` | — |
| `deployer/actions.ts` | Partial | `MAX_QUESTION_OUTCOMES`, `RegisterAndAssociateNamedOutcomeParams`, `RegisterQuestionParams`, `RegisterStandaloneOutcomeParams`, `SetSubDeployersParams`, `SettleQuestionParams`, `SettleableOutcome`, `VENUE_NAME_RE`, `normalizeVenueName`, `sortedKeywordPairs`, `venueNameError` | [`crates/hip4/src/deployer`](crates/hip4/src/deployer), [`crates/hip/src/signing`](crates/hip/src/signing) |
| `deployer/agent.ts` | Missing | `AGENT_APPROVAL_MAX_DAYS`, `AgentStatus`, `NAMED_AGENT_SLOTS`, `activeAgents`, `agentStatus`, `expiringAgents`, `findAgent` | — |
| `deployer/deployer.ts` | Partial | `HIP4DeployerAdapter`, `HIP4DeployerAdapterOptions` | [`crates/hip4/src/deployer`](crates/hip4/src/deployer), [`crates/hip/src/signing`](crates/hip/src/signing) |
| `deployer/error.ts` | Partial | `DeployerError` | [`crates/hip4/src/deployer`](crates/hip4/src/deployer), [`crates/hip/src/signing`](crates/hip/src/signing) |
| `deployer/fees.ts` | Missing | `BASE_TAKER_RATE`, `FeeSplit`, `feeAmounts`, `feeSplit` | — |
| `deployer/fees.ts` | Partial | `FEE_SCALE_MAX`, `FEE_SCALE_MIN` | [`crates/hip4/src/deployer`](crates/hip4/src/deployer), [`crates/hip/src/signing`](crates/hip/src/signing) |
| `deployer/keywords.ts` | Implemented | `canonicalKeywords`, `eventAtFrom`, `perpFrom`, `questionByOutcome`, `readDeployedOutcome`, `readDeployedOutcomes`, `resolutionDeadlineFrom`, `scalarBandFrom`, `thresholdFrom` | [`crates/hip4/src/template.rs`](crates/hip4/src/template.rs), [`crates/hip4/src/stamp.rs`](crates/hip4/src/stamp.rs), [`crates/hip4/src/keyword.rs`](crates/hip4/src/keyword.rs) |
| `deployer/keywords.ts` | Partial | `DeployedOutcome`, `EVENT_KEYWORDS`, `KEYWORD_ALIASES`, `PERP_KEYWORDS`, `RESOLUTION_DEADLINE_KEYWORDS`, `THRESHOLD_KEYWORDS` | [`crates/hip4/src/template.rs`](crates/hip4/src/template.rs), [`crates/hip4/src/stamp.rs`](crates/hip4/src/stamp.rs), [`crates/hip4/src/keyword.rs`](crates/hip4/src/keyword.rs) |
| `deployer/multisig.ts` | Missing | `ABSTRACTION_WIRE_VALUES`, `signMultiSigInnerUserSignedAction`, `withMultiSigTypes` | — |
| `deployer/multisig.ts` | Partial | `BuildMultiSigActionParams`, `MultiSigInnerParams`, `buildMultiSigAction`, `minimalSignatureHex`, `multiSigActionHash`, `multiSigPayloadAction`, `signMultiSigEnvelope`, `signMultiSigInnerL1Action` | [`crates/hip4/src/deployer`](crates/hip4/src/deployer), [`crates/hip/src/signing`](crates/hip/src/signing) |
| `deployer/settlement.ts` | Missing | `SettlementState`, `SettlementStatus`, `SettlementSuggestion`, `SettlementWindow`, `settlementQueue`, `settlementStatus`, `suggestPriceSettlement` | — |
| `deployer/signing-types.ts` | Missing | `APPROVE_AGENT_TYPES`, `CONVERT_TO_MULTI_SIG_USER_TYPES`, `C_DEPOSIT_TYPES`, `C_WITHDRAW_TYPES`, `Eip712Fields`, `Eip712Types`, `TOKEN_DELEGATE_TYPES`, `USER_SET_ABSTRACTION_TYPES` | — |
| `deployer/signing-types.ts` | Partial | `SEND_MULTI_SIG_TYPES` | [`crates/hip4/src/deployer`](crates/hip4/src/deployer), [`crates/hip/src/signing`](crates/hip/src/signing) |
| `deployer/status.ts` | Missing | `DEPLOYER_LIMITS`, `DeployerLimits`, `DeployerSnapshot`, `DeployerStep`, `DeployerStepsOptions`, `ReadDeployerSnapshotOptions`, `canDeploy`, `deployBlockedReason`, `deployerSteps`, `isDeployerAbstraction`, `readDeployerSnapshot` | — |
| `deployer/templates.ts` | Implemented | `assertTemplateInstance`, `findTemplate`, `instanceDescription`, `namedOutcomeTemplates`, `parseInstanceDescription`, `parseSeriesId`, `parseTemplateStamp`, `placeholdersIn`, `renderTemplateText`, `requireTemplate`, `seriesFacts`, `splitBySeries`, `supersededBy`, `templateIdOfOutcome`, `templateParentId`, `templateRoleKind`, `templateSideNames`, `toTemplateStamp`, `unfillablePlaceholders`, `validateKeywordValue`, `validateTemplateInstance` | [`crates/hip4/src/template.rs`](crates/hip4/src/template.rs), [`crates/hip4/src/stamp.rs`](crates/hip4/src/stamp.rs), [`crates/hip4/src/keyword.rs`](crates/hip4/src/keyword.rs) |
| `deployer/templates.ts` | Partial | `KEYWORD_HINTS`, `MAX_KEYWORD_HORIZON_MS`, `SeriesFacts`, `SeriesId`, `TemplateProblem`, `ValidateKeywordOptions` | [`crates/hip4/src/template.rs`](crates/hip4/src/template.rs), [`crates/hip4/src/stamp.rs`](crates/hip4/src/stamp.rs), [`crates/hip4/src/keyword.rs`](crates/hip4/src/keyword.rs) |
| `deployer/types.ts` | Implemented | `HLApproveAgentAction` | `actions::ApproveAgent` |
| `deployer/types.ts` | Missing | `HLAbstractionSetting`, `HLAccountAction`, `HLCDepositAction`, `HLCWithdrawAction`, `HLConvertToMultiSigUserAction`, `HLTokenDelegateAction`, `HLUserSetAbstractionAction`, `HLUserSignedEnvelope` | — |
| `deployer/types.ts` | Partial | `DeployerActionResult`, `HLActivateOutcomeDeployerAction`, `HLDeployerAction`, `HLMultiSigAction`, `HLNetwork`, `HLOutcomeDeployAction`, `HLOutcomeSettlement`, `HLRegisterAndAssociateNamedOutcomeAction`, `HLRegisterQuestionAction`, `HLRegisterStandaloneOutcomeAction`, `HLSetSubDeployersAction`, `HLSettleOutcomeAction`, `HLSettleQuestionAction`, `HLSubDeployerEntry`, `HLSubDeployerVariant`, `HLTemplateInstance` | [`crates/hip4/src/deployer`](crates/hip4/src/deployer), [`crates/hip/src/signing`](crates/hip/src/signing) |
| `outcome-rewards/api.ts` | Partial | `ListOptions`, `OutcomeRewardsRequestOptions` | [`crates/hip4/src/rewards.rs`](crates/hip4/src/rewards.rs) |
| `outcome-rewards/config.ts` | Partial | `OUTCOME_REWARDS_CONFIG` | [`crates/hip4/src/rewards.rs`](crates/hip4/src/rewards.rs) |
| `outcome-rewards/index.ts` | Partial | `outcomeRewards` | [`crates/hip4/src/rewards.rs`](crates/hip4/src/rewards.rs) |
| `outcome-rewards/types.ts` | Missing | `OutcomeRewardStatus`, `OutcomeRewardsLeaderboardEntry`, `OutcomeRewardsMarketId`, `OutcomeRewardsPeriodState`, `OutcomeRewardsPeriodType`, `OutcomeRewardsTodayTotals`, `OutcomeRewardsWalletReward`, `OutcomeRewardsWalletSummary`, `OutcomeRewardsWindowTotals` | — |
| `outcome-rewards/types.ts` | Partial | `OutcomeRewardsError`, `OutcomeRewardsPeriod`, `OutcomeRewardsProgrammeTotals` | [`crates/hip4/src/rewards.rs`](crates/hip4/src/rewards.rs) |
| `streams/candle-utils.ts` | Partial | `PriceFeedCandle`, `candleBoundaryMs`, `intervalToMs`, `processTick` | Outcome midpoint OHLC accumulation in `chart::PriceFeed` |
| `streams/perp-price-feed.ts` | Partial | `PerpPriceFeedOptions`, `PerpPriceFeedSnapshot`, `createPerpPriceFeed` | Pull-driven `PriceFeed`, exchange candles, explicit window, no synthetic gap bars |
| `streams/price-feed.ts` | Partial | `PriceFeedOptions`, `PriceFeedSnapshot`, `createPriceFeed` | Pull-driven `PriceFeed`, per-side history and midpoint updates |
| `types/account.ts` | Missing | `PredictionAuthState` | — |
| `types/account.ts` | Implemented | `PredictionActivity`, `PredictionPosition` | [`crates/hip4/src/read/portfolio.rs`](crates/hip4/src/read/portfolio.rs) |
| `types/event.ts` | Partial | `PredictionCategory`, `PredictionEvent`, `PredictionEventStatus`, `PredictionMarket`, `PredictionOutcome` | `events::Category`, `Event`, `EventMarket`, `EventSide`; no volume or end date, status is `active` only |
| `types/hip4-market.ts` | Missing | `BaseMarket`, `DefaultBinaryMarket`, `FetchMarketsParams`, `FetchMarketsResult`, `HIP4Market`, `LabelledBinaryMarket`, `MarketSide`, `MarketType`, `MarketsByQuestion`, `MarketsByType`, `MultiOutcomeMarket`, `PriceBucketMarket` | — |
| `types/market.ts` | Partial | `PredictionPrice` | Two-sided `MarketPrice`, optional quotes and observation time |
| `types/market.ts` | Partial | `PredictionOrderBook`, `PredictionOrderBookLevel`, `PredictionTrade` | [`crates/hip/src/market_data.rs`](crates/hip/src/market_data.rs) |
| `types/trading.ts` | Partial | `PredictionBatchOrderResult`, `PredictionModifyParams` | `BatchResults`, `modify_order`, `modify_orders` |
| `types/trading.ts` | Partial | `SubBuilder` | `BuilderFee::with_splits` accepts raw share units |
| `types/trading.ts` | Partial | `PredictionCancelParams`, `PredictionOrderParams`, `PredictionOrderResult` | [`crates/hip4/src/trading.rs`](crates/hip4/src/trading.rs) |
| `utils/orderbook.ts` | Missing | `TradeCostResult`, `computeEstimatedCost`, `computePotentialReturn`, `computeTradeCost` | — |

</details>

<details>
<summary>Adapter and client methods</summary>

Lifecycle methods map to constructing and dropping Rust clients. Signer objects map to per-call signing callbacks.

| TS surface | Status | Methods |
| --- | --- | --- |
| HIP4Client | Implemented | `fetchApprovedBuilders`, `fetchMaxBuilderFee` |
| HIP4Client | Implemented | `fetchL2Book`, `fetchOutcomeMeta`, `fetchOutcomeTemplates`, `fetchRecentTrades`, `fetchSettledOutcome` |
| HIP4Client | Partial | `cancelOrder`, `closeWs`, `fetchFrontendOpenOrders`, `fetchSpotClearinghouseState`, `fetchUserFills`, `placeOrder`, `submitAction`, `subscribe` |
| HIP4Client | Implemented | `modifyOrder` (single limit order by exchange ID) |
| HIP4Client | Implemented | `batchModifyOrders` (outcome limits by exchange ID) |
| HIP4Client | Implemented | `fetchAllMids`, `fetchUserFillsByTime`, `fetchUserNonFundingLedgerUpdates` |
| HIP4Client | Implemented | `fetchCandleSnapshot`, `fetchSpotAssetCtxs`, `fetchSpotAssetCtx` (optional midpoint) |
| HIP4Client | Implemented | `fetchUserAbstraction` via `InfoClient::request` with `UserAbstractionRequest` |
| HIP4Client | Missing | `fetchClearinghouseState`, `fetchDelegatorSummary`, `fetchExtraAgents`, `fetchMultiSigSigners`, `fetchReferralState`, `fetchUserFees`, `fetchUserRole`, `submitUserSignedAction` |
| HIP4DeployerAdapter | Implemented | `fetchTemplates` |
| HIP4DeployerAdapter | Partial | `activate`, `buildMultiSig`, `deactivate`, `fetchDeployedOutcomes`, `fetchOutcome`, `fetchQuestion`, `registerAndAssociateNamedOutcome`, `registerQuestion`, `registerStandaloneOutcome`, `setSigner`, `setSubDeployers`, `settleOutcome`, `settleQuestion` |
| HIP4DeployerAdapter | Missing | `approveAgent`, `convertToMultiSigUser`, `delegate`, `fetchSettlementQueue`, `fetchSnapshot`, `setAbstraction`, `stakeDeposit`, `stakeWithdraw`, `submitMultiSig` |
| HIP4EventAdapter | Partial | `fetchMarkets`, `getParsedSideNameResolver`, `getSideNameResolver` |
| HIP4EventAdapter | Implemented | `fetchCategories` (static category IDs) |
| HIP4EventAdapter | Partial | `fetchEvent`, `fetchEvents` (discovery fields, filters, pagination, optional price enrichment) |
| HIP4EventAdapter | Implemented | `subscribeOutcomeMetaUpdates` |
| HIP4EventAdapter | Missing | `ensureSideNames` |
| HIP4AccountAdapter | Implemented | `fetchActivity`, `fetchBalance`, `fetchOpenOrders`, `fetchPositions` |
| HIP4AccountAdapter | Implemented | `subscribePositions` (blocking polling iterator, drop to unsubscribe) |
| HIP4Auth | Partial | `getSigner`, `initAuth` |
| HIP4Auth | Missing | `clearAuth`, `getAuthStatus` |
| HIP4MarketDataAdapter | Implemented | `fetchOrderBook`, `fetchTrades`, `subscribeOrderBook`, `subscribeTrades` |
| HIP4MarketDataAdapter | Partial | `destroy` |
| HIP4MarketDataAdapter | Implemented | `fetchCandles`, `fetchPrice`, `subscribeActiveAssetCtx`, `subscribeAllMids`, `subscribePerpAssetCtx`, `subscribePrice`, `subscribeSpotAssetCtxs` |
| HIP4TradingAdapter | Partial | `cancelOrder`, `placeOrder` |
| HIP4TradingAdapter | Implemented | `placeOrders` (mixed limit/market with indexed receipts), batch cancellation by exchange ID |
| HIP4TradingAdapter | Implemented | `scheduleCancel`, `modifyOrder` (single limit order by exchange ID) |
| HIP4TradingAdapter | Implemented | `mergeOutcome`, `mergeQuestion`, `negateOutcome`, `splitOutcome` |
| HIP4TradingAdapter | Implemented | `minOrderNotional` |
| HIP4WalletAdapter | Partial | `setSigner` |
| HIP4WalletAdapter | Partial | `agentSetAbstraction`, `setReferrer` have offline action builders |
| HIP4WalletAdapter | Missing | `buyHype`, `buyUsdh`, `sellHype`, `sellUsdh`, `sendAsset`, `sendSpotTokenToEvm`, `sendToEvmWithData`, `sendUsdcToEvm`, `spotSend`, `transferToPerps`, `transferToSpot`, `usdClassTransfer`, `usdSend`, `withdraw` |
| HyperliquidHip4Adapter | Partial | `destroy`, `initialize` |
| outcomeRewards | Partial | `programme`, `periods` |
| outcomeRewards | Missing | `wallet`, `leaderboard` |

</details>
