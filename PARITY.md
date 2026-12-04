# TypeScript SDK parity

How this SDK compares with [`@outcome.xyz/hip4`](https://github.com/Outcome-xyz/hip4), and how that is checked.

**Baseline:** `@outcome.xyz/hip4` 1.4.0 at [`2b08a86`](https://github.com/Outcome-xyz/hip4/tree/2b08a86c1c84cedb609056e0a38925f46b2be0f5). Last reviewed 3 December 2026.

Parity is tracked at three levels:

1. **Implemented**: Rust offers the operation.
2. **Verified offline**: Rust reproduces the reference output, meaning the TypeScript SDK's actions, hashes and results, or the official Python SDK's signing vectors.
3. **Verified on testnet**: exercised against the live exchange.

A typed equivalent alone proves nothing about wire format or signatures. Only levels 2 and 3 do.

## Workflows

| Area | In Rust | Verified offline | Verified on testnet |
| --- | --- | --- | --- |
| Limit and market orders | GTC, IOC, post-only; whole or decimal shares; protected buy/sell; native market orders; minimum-notional checks; status and cancel by client ID | TS fixtures for GTC partial fill, IOC, post-only, market buy/sell, unmatched rejection, uncertain writes | GTC partial fill (13 of 20 at 0.51), cancel, fees and balances; IOC (14 of 20, no remainder); post-only rejected when crossing, rested and canceled otherwise |
| Batches and order management | Mixed limit/market batches, batch cancel by exchange ID, single and batch modify, scheduled cancel-all | Per-entry statuses, bare acknowledgements, uncertain submissions, mixed-validity batches | Single modify (21 @ 0.49 → 22 @ 0.47); batch place and cancel with mixed results. **Pending:** batch modify, mixed market/limit batch, scheduled cancel |
| Builder fees | Master-wallet approval and revocation, ceiling and approved-builder reads, per-order overrides, splits | Approval digest, defaults, overrides, split batches | **Pending:** fee charged on a fill, split attribution |
| Share conversions | Split, merge outcome, merge question, negate; exact or maximum amounts | Six TS action and signing vectors | **Pending** |
| Discovery and market data | Metadata, templates, settlements, books, trades; event catalog with search, categories and pagination; two-sided prices; candles; live outcome and perp charts; asset contexts; catalog updates; WebSocket reconnect | TS fixtures for events, prices, candle requests and subscription channels; reconnect replay; catalog update payloads | Public reads |
| Accounts | Spot balances, open orders across venues, fills, 30-day outcome activity, non-funding ledger, marked positions, ten-second polling | TS replay on fixed and testnet snapshots | Read-only account example |
| Deployer | Activation, registration, settlement, sub-deployers, multisig digests | Python SDK vectors; loopback submission | **Pending:** live deployment and settlement |
| Rewards | Programme totals and periods | Read fixtures | — |

## Not yet in Rust

- **Wallet and funding:** agent approval, USD and spot transfers, withdrawals, EVM bridging, HYPE and USDH swaps, referrer.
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
- **Sub-builder shares are raw units.** Rust takes 0.001% units only, with no `sharePercent`. The limits (five entries, 100,000 total) are enforced but not exported.
- **Networks are explicit.** Rust clients take a network or URL. The TS adapter defaults to testnet.
- **The runtime model differs.** Typed info reads and deployer submissions support async HTTP, retail trading uses blocking HTTP, WebSocket is async, and price feeds are pull-driven. Perp charts show gaps rather than synthetic bars. Browser wallet prompts have no Rust equivalent.

## Checking parity

```sh
just vectors                        # signing vectors vs the Python SDK
TS_SDK=../hip4 just parity-ts       # TS fixtures vs a hip4 checkout with dependencies installed
just test                           # Rust against all committed fixtures
```

The fixtures live with the tests that read them: [`signing/tests/parity`](signing/tests/parity), [`deployer/tests/parity`](deployer/tests/parity), [`core/tests/parity`](core/tests/parity) (events, market data) and [`client/tests/parity`](client/tests/parity) (orders, portfolio). Each fixture sits next to the script that generates it.

To replay a live snapshot, pass captured `outcomeMeta` and `outcomeTemplates` responses to `generate-events.cjs`, then point `HIP4_EVENT_FIXTURE` at the output. For accounts, pass a JSON snapshot with `meta`, `templates`, `mids`, `balances` and `fills` to `generate-portfolio.cjs`, then use `HIP4_PORTFOLIO_FIXTURE`.

When bumping the baseline:

1. Update the commit above.
2. Run `just parity-ts`.
3. List the exports of both TS entry points (`src/index.ts`, `src/types/index.ts`) and the public class methods.
4. Update the inventory below.

## Export inventory

Every public TS name, mapped to its Rust equivalent. **Partial** means Rust covers part of the shape, workflow or configuration.

<details>
<summary>Exports by module</summary>

| TS defining module | Status | Public names | Rust surface |
| --- | --- | --- | --- |
| `adapter/factory.ts` | Partial | `CreateHIP4AdapterConfig`, `createHIP4Adapter` | client/src, core/src/read |
| `adapter/hyperliquid/agent-wallet.ts` | Partial | `getBuilderFeeApprovalTypedData` | Wallet signing digest |
| `adapter/hyperliquid/agent-wallet.ts` | Implemented | `submitBuilderFeeApproval` | Verified master-wallet submission |
| `adapter/hyperliquid/agent-wallet.ts` | Missing | `getAgentApprovalTypedData`, `submitAgentApproval` | — |
| `adapter/hyperliquid/auth.ts` | Partial | `HIP4Auth` | client/src, core/src/read |
| `adapter/hyperliquid/client.ts` | Implemented | `sideCoin` | client/src, core/src/read |
| `adapter/hyperliquid/client.ts` | Missing | `isUsdClassTransferRequired`, `outcomeCoin`, `parseOutcomeCoin`, `parseSideCoin` | — |
| `adapter/hyperliquid/client.ts` | Partial | `ALL_DEXS`, `HIP4Client`, `HIP4ClientConfig`, `HIP4ConnectionEvent`, `HLApiError`, `sideAssetId` | client/src, core/src/read |
| `adapter/hyperliquid/core-evm-system-address.ts` | Missing | `HYPE_CORE_EVM_SYSTEM_ADDRESS`, `MAX_CORE_EVM_TOKEN_INDEX`, `deriveCoreEvmSystemAddress` | — |
| `adapter/hyperliquid/core-to-evm-fees.ts` | Missing | `CORE_TO_EVM_GAS_LIMIT`, `CoreToEvmFeeBreakdown`, `CoreToEvmFeeInputs`, `estimateCoreToEvmFee`, `medianBaseFeeWei` | — |
| `adapter/hyperliquid/events.ts` | Partial | `HIP4EventAdapter` | client/src, core/src/read |
| `adapter/hyperliquid/hype-spot-mark-px.ts` | Missing | `HYPE_USDC_SPOT_INDEX_MAINNET`, `HYPE_USDC_SPOT_INDEX_TESTNET`, `HYPE_USDC_SPOT_PAIR_MAINNET`, `HYPE_USDC_SPOT_PAIR_TESTNET`, `SelectHypeSpotMarkPxOptions`, `SpotMetaShape`, `findHypeUsdcSpotPairCoin`, `selectHypeSpotMarkPx` | — |
| `adapter/hyperliquid/market-classification.ts` | Missing | `QuestionIndex`, `buildQuestionIndex`, `classifyAllOutcomes`, `classifyOutcome`, `getPriceBucketBounds` | — |
| `adapter/hyperliquid/market-discovery.ts` | Missing | `ParsedDescription`, `ParsedPriceBucketDescription`, `PriceBinaryMarket`, `discoverPriceBinaryMarkets`, `formatMarketLabel`, `parseDescription`, `parsePriceBucketDescription`, `periodMinutes`, `timeToExpiry` | — |
| `adapter/hyperliquid/pricing.ts` | Missing | `MIN_NOTIONAL`, `computeTickSize`, `formatPrice`, `getMinShares`, `roundToTick` | — |
| `adapter/hyperliquid/pricing.ts` | Partial | `formatOutcomePrice`, `stripZeros` | client/src, core/src/read |
| `adapter/hyperliquid/signing.ts` | Implemented | `createL1ActionHash` | signing/src |
| `adapter/hyperliquid/signing.ts` | Partial | `AGENT_DOMAIN`, `AGENT_TYPES`, `bytesToHex` | signing/src |
| `adapter/hyperliquid/sub-builders.ts` | Partial | `MAX_SUB_BUILDERS`, `SUB_BUILDER_SHARE_TOTAL` | Enforced by `BuilderFee::with_splits`, not exported |
| `adapter/hyperliquid/trading.ts` | Implemented | `MergeOutcomeParams`, `MergeQuestionParams`, `NegateOutcomeParams`, `SplitOutcomeParams` | `ShareConversion`, `MergeAmount` |
| `adapter/hyperliquid/trading.ts` | Partial | `HIP4TradingAdapter`, `TradingAdapterConfig`, `formatPredictionPrice` | client/src, core/src/read |
| `adapter/hyperliquid/types.ts` | Implemented | `HLMergeOutcomeAction`, `HLMergeQuestionAction`, `HLNegateOutcomeAction`, `HLSplitOutcomeAction`, `HLUserOutcomeAction` | Signed share conversions |
| `adapter/hyperliquid/types.ts` | Implemented | `HLLedgerDelta`, `HLLedgerUpdate` | Timestamp, transaction hash and extensible delta fields |
| `adapter/hyperliquid/types.ts` | Partial | `HLCandle`, `HLWsActivePerpAssetCtxData`, `HLWsActiveSpotAssetCtxData`, `HLWsAllMidsData`, `HLWsOutcomeMetaSideSpec`, `HLWsOutcomeMetaUpdate`, `HLWsOutcomeMetaUpdates`, `HLWsOutcomeSpec`, `HLWsQuestionSpec`, `HLWsSpotAssetCtxItem`, `HLWsSpotAssetCtxsData` | Typed candles, mids, contexts and catalog change payloads |
| `adapter/hyperliquid/types.ts` | Missing | `HLClearinghouseState`, `HLDelegatorSummary`, `HLExtraAgent`, `HLMultiSigSigners`, `HLReferralState`, `HLUserAbstraction`, `HLUserFees`, `HLUserRoleResponse`, `HLWebData3`, `HLWsBboData`, `HLWsClearinghouseStateEvent`, `HLWsOpenOrdersEvent`, `HLWsSpotStateEvent`, `HLWsUserFillsEvent` | — |
| `adapter/hyperliquid/types.ts` | Partial | `HLScheduleCancelAction` | Built untyped by `ExchangeClient::schedule_cancel` |
| `adapter/hyperliquid/types.ts` | Partial | `HIP4Signer`, `HLCancelResponse`, `HLCancelStatus`, `HLDeployerEntry`, `HLFill`, `HLFrontendOrder`, `HLKeywordHint`, `HLOutcome`, `HLOutcomeMeta`, `HLOutcomeTemplate`, `HLQuestion`, `HLSettledOutcome`, `HLSignature`, `HLSpotClearinghouseState`, `HLTemplateRole`, `HLTemplateRoleKind`, `HLWsL2BookData`, `HLWsTradesEvent`, `normalizeSignature`, `splitHexSignature` | client/src, core/src/read |
| `adapter/hyperliquid/wallet.ts` | Missing | `HIP4WalletAdapter`, `SpotSendParams`, `USDC_HL_TOKEN_MAINNET`, `USDC_HL_TOKEN_TESTNET`, `USDH_ASSET_ID`, `USDH_ASSET_ID_MAINNET`, `USDH_ASSET_ID_TESTNET`, `USDH_CORE_DECIMALS`, `USDH_EVM_ADDRESS_MAINNET`, `USDH_EVM_ADDRESS_TESTNET`, `USDH_EVM_DECIMALS`, `USDH_HL_TOKEN_MAINNET`, `USDH_HL_TOKEN_TESTNET`, `USDH_SPOT_INDEX_MAINNET`, `USDH_SPOT_INDEX_TESTNET`, `USDH_SPOT_PAIR`, `USDH_SPOT_PAIR_MAINNET`, `USDH_SPOT_PAIR_TESTNET`, `USDH_TOKEN_HASH_MAINNET`, `USDH_TOKEN_HASH_TESTNET`, `USDH_TOKEN_INDEX_MAINNET`, `USDH_TOKEN_INDEX_TESTNET`, `UsdClassTransferParams`, `UsdSendParams`, `WithdrawParams` | — |
| `adapter/types.ts` | Missing | `PredictionWalletAdapter`, `WalletActionResult` | — |
| `adapter/types.ts` | Partial | `PredictionAccountAdapter`, `PredictionAuthAdapter`, `PredictionEventAdapter`, `PredictionMarketDataAdapter`, `PredictionTradingAdapter`, `PredictionsAdapter`, `Unsubscribe` | client/src, core/src/read |
| `deployer/actions.ts` | Implemented | `buildActivateDeployerAction`, `buildDeactivateDeployerAction`, `buildOutcomeSettlement`, `buildRegisterAndAssociateNamedOutcomeAction`, `buildRegisterQuestionAction`, `buildRegisterStandaloneOutcomeAction`, `buildSetSubDeployersAction`, `buildSettleOutcomeAction`, `buildSettleQuestionAction`, `lowerAddress`, `normalizeFeeScale`, `normalizeSettleFraction` | deployer/src and signing/src |
| `deployer/actions.ts` | Missing | `ApproveAgentParams`, `ConvertToMultiSigUserParams`, `HYPE_WEI_DECIMALS`, `buildApproveAgentAction`, `buildCDepositAction`, `buildCWithdrawAction`, `buildConvertToMultiSigUserAction`, `buildTokenDelegateAction`, `buildUserSetAbstractionAction`, `hypeToWei`, `nextNonce`, `signatureChainId`, `userSignedEnvelope` | — |
| `deployer/actions.ts` | Partial | `MAX_QUESTION_OUTCOMES`, `RegisterAndAssociateNamedOutcomeParams`, `RegisterQuestionParams`, `RegisterStandaloneOutcomeParams`, `SetSubDeployersParams`, `SettleQuestionParams`, `SettleableOutcome`, `VENUE_NAME_RE`, `normalizeVenueName`, `sortedKeywordPairs`, `venueNameError` | deployer/src and signing/src |
| `deployer/agent.ts` | Missing | `AGENT_APPROVAL_MAX_DAYS`, `AgentStatus`, `NAMED_AGENT_SLOTS`, `activeAgents`, `agentStatus`, `expiringAgents`, `findAgent` | — |
| `deployer/deployer.ts` | Partial | `HIP4DeployerAdapter`, `HIP4DeployerAdapterOptions` | deployer/src and signing/src |
| `deployer/error.ts` | Partial | `DeployerError` | deployer/src and signing/src |
| `deployer/fees.ts` | Missing | `BASE_TAKER_RATE`, `FeeSplit`, `feeAmounts`, `feeSplit` | — |
| `deployer/fees.ts` | Partial | `FEE_SCALE_MAX`, `FEE_SCALE_MIN` | deployer/src and signing/src |
| `deployer/keywords.ts` | Implemented | `canonicalKeywords`, `eventAtFrom`, `perpFrom`, `questionByOutcome`, `readDeployedOutcome`, `readDeployedOutcomes`, `resolutionDeadlineFrom`, `scalarBandFrom`, `thresholdFrom` | core/src/template.rs, stamp.rs, keyword.rs |
| `deployer/keywords.ts` | Partial | `DeployedOutcome`, `EVENT_KEYWORDS`, `KEYWORD_ALIASES`, `PERP_KEYWORDS`, `RESOLUTION_DEADLINE_KEYWORDS`, `THRESHOLD_KEYWORDS` | core/src/template.rs, stamp.rs, keyword.rs |
| `deployer/multisig.ts` | Missing | `ABSTRACTION_WIRE_VALUES`, `signMultiSigInnerUserSignedAction`, `withMultiSigTypes` | — |
| `deployer/multisig.ts` | Partial | `BuildMultiSigActionParams`, `MultiSigInnerParams`, `buildMultiSigAction`, `minimalSignatureHex`, `multiSigActionHash`, `multiSigPayloadAction`, `signMultiSigEnvelope`, `signMultiSigInnerL1Action` | deployer/src and signing/src |
| `deployer/settlement.ts` | Missing | `SettlementState`, `SettlementStatus`, `SettlementSuggestion`, `SettlementWindow`, `settlementQueue`, `settlementStatus`, `suggestPriceSettlement` | — |
| `deployer/signing-types.ts` | Missing | `APPROVE_AGENT_TYPES`, `CONVERT_TO_MULTI_SIG_USER_TYPES`, `C_DEPOSIT_TYPES`, `C_WITHDRAW_TYPES`, `Eip712Fields`, `Eip712Types`, `TOKEN_DELEGATE_TYPES`, `USER_SET_ABSTRACTION_TYPES` | — |
| `deployer/signing-types.ts` | Partial | `SEND_MULTI_SIG_TYPES` | deployer/src and signing/src |
| `deployer/status.ts` | Missing | `DEPLOYER_LIMITS`, `DeployerLimits`, `DeployerSnapshot`, `DeployerStep`, `DeployerStepsOptions`, `ReadDeployerSnapshotOptions`, `canDeploy`, `deployBlockedReason`, `deployerSteps`, `isDeployerAbstraction`, `readDeployerSnapshot` | — |
| `deployer/templates.ts` | Implemented | `assertTemplateInstance`, `findTemplate`, `instanceDescription`, `namedOutcomeTemplates`, `parseInstanceDescription`, `parseSeriesId`, `parseTemplateStamp`, `placeholdersIn`, `renderTemplateText`, `requireTemplate`, `seriesFacts`, `splitBySeries`, `supersededBy`, `templateIdOfOutcome`, `templateParentId`, `templateRoleKind`, `templateSideNames`, `toTemplateStamp`, `unfillablePlaceholders`, `validateKeywordValue`, `validateTemplateInstance` | core/src/template.rs, stamp.rs, keyword.rs |
| `deployer/templates.ts` | Partial | `KEYWORD_HINTS`, `MAX_KEYWORD_HORIZON_MS`, `SeriesFacts`, `SeriesId`, `TemplateProblem`, `ValidateKeywordOptions` | core/src/template.rs, stamp.rs, keyword.rs |
| `deployer/types.ts` | Missing | `HLAbstractionSetting`, `HLAccountAction`, `HLApproveAgentAction`, `HLCDepositAction`, `HLCWithdrawAction`, `HLConvertToMultiSigUserAction`, `HLTokenDelegateAction`, `HLUserSetAbstractionAction`, `HLUserSignedEnvelope` | — |
| `deployer/types.ts` | Partial | `DeployerActionResult`, `HLActivateOutcomeDeployerAction`, `HLDeployerAction`, `HLMultiSigAction`, `HLNetwork`, `HLOutcomeDeployAction`, `HLOutcomeSettlement`, `HLRegisterAndAssociateNamedOutcomeAction`, `HLRegisterQuestionAction`, `HLRegisterStandaloneOutcomeAction`, `HLSetSubDeployersAction`, `HLSettleOutcomeAction`, `HLSettleQuestionAction`, `HLSubDeployerEntry`, `HLSubDeployerVariant`, `HLTemplateInstance` | deployer/src and signing/src |
| `outcome-rewards/api.ts` | Partial | `ListOptions`, `OutcomeRewardsRequestOptions` | core/src/read.rs (RewardsClient) |
| `outcome-rewards/config.ts` | Partial | `OUTCOME_REWARDS_CONFIG` | core/src/read.rs (RewardsClient) |
| `outcome-rewards/index.ts` | Partial | `outcomeRewards` | core/src/read.rs (RewardsClient) |
| `outcome-rewards/types.ts` | Missing | `OutcomeRewardStatus`, `OutcomeRewardsLeaderboardEntry`, `OutcomeRewardsMarketId`, `OutcomeRewardsPeriodState`, `OutcomeRewardsPeriodType`, `OutcomeRewardsTodayTotals`, `OutcomeRewardsWalletReward`, `OutcomeRewardsWalletSummary`, `OutcomeRewardsWindowTotals` | — |
| `outcome-rewards/types.ts` | Partial | `OutcomeRewardsError`, `OutcomeRewardsPeriod`, `OutcomeRewardsProgrammeTotals` | core/src/read.rs (RewardsClient) |
| `streams/candle-utils.ts` | Partial | `PriceFeedCandle`, `candleBoundaryMs`, `intervalToMs`, `processTick` | Outcome midpoint OHLC accumulation in `chart::PriceFeed` |
| `streams/perp-price-feed.ts` | Partial | `PerpPriceFeedOptions`, `PerpPriceFeedSnapshot`, `createPerpPriceFeed` | Pull-driven `PriceFeed`, exchange candles, explicit window, no synthetic gap bars |
| `streams/price-feed.ts` | Partial | `PriceFeedOptions`, `PriceFeedSnapshot`, `createPriceFeed` | Pull-driven `PriceFeed`, per-side history and midpoint updates |
| `types/account.ts` | Missing | `PredictionAuthState` | — |
| `types/account.ts` | Implemented | `PredictionActivity`, `PredictionPosition` | client/src, core/src/read |
| `types/event.ts` | Partial | `PredictionCategory`, `PredictionEvent`, `PredictionEventStatus`, `PredictionMarket`, `PredictionOutcome` | `events::Category`, `Event`, `EventMarket`, `EventSide`; no volume or end date, status is `active` only |
| `types/hip4-market.ts` | Missing | `BaseMarket`, `DefaultBinaryMarket`, `FetchMarketsParams`, `FetchMarketsResult`, `HIP4Market`, `LabelledBinaryMarket`, `MarketSide`, `MarketType`, `MarketsByQuestion`, `MarketsByType`, `MultiOutcomeMarket`, `PriceBucketMarket` | — |
| `types/market.ts` | Partial | `PredictionPrice` | Two-sided `MarketPrice`, optional quotes and observation time |
| `types/market.ts` | Partial | `PredictionOrderBook`, `PredictionOrderBookLevel`, `PredictionTrade` | client/src, core/src/read |
| `types/trading.ts` | Partial | `PredictionBatchOrderResult`, `PredictionModifyParams` | `BatchResults`, `modify_order`, `modify_orders` |
| `types/trading.ts` | Partial | `SubBuilder` | `BuilderFee::with_splits` accepts raw share units |
| `types/trading.ts` | Partial | `PredictionCancelParams`, `PredictionOrderParams`, `PredictionOrderResult` | client/src, core/src/read |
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
| HIP4Client | Missing | `fetchClearinghouseState`, `fetchDelegatorSummary`, `fetchExtraAgents`, `fetchMultiSigSigners`, `fetchReferralState`, `fetchUserAbstraction`, `fetchUserFees`, `fetchUserRole`, `submitUserSignedAction` |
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
| HIP4WalletAdapter | Missing | `agentSetAbstraction`, `buyHype`, `buyUsdh`, `sellHype`, `sellUsdh`, `sendAsset`, `sendSpotTokenToEvm`, `sendToEvmWithData`, `sendUsdcToEvm`, `setReferrer`, `spotSend`, `transferToPerps`, `transferToSpot`, `usdClassTransfer`, `usdSend`, `withdraw` |
| HyperliquidHip4Adapter | Partial | `destroy`, `initialize` |
| outcomeRewards | Partial | `programme`, `periods` |
| outcomeRewards | Missing | `wallet`, `leaderboard` |

</details>
