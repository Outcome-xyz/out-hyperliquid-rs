#!/usr/bin/env node
// Reference vectors from @outcome.xyz/hip4, generated offline.
//
// Drives hip4's own adapter (`createHIP4Adapter`, its trading and wallet adapters) and its
// approval helpers with throwaway keys and a fixed clock, and records exactly what hip4
// would post to Hyperliquid. Nothing leaves the machine: `fetch` is replaced before any
// adapter exists, `/exchange` requests are recorded and answered locally, and any other
// request throws. `adapter.initialize()` is never called; it is the only `/info` caller on
// these paths.
//
// Each vector carries the core's input (`coreInput`, the same shape as the Python SDK
// vectors in ../trading-vectors.json), the hip4 call that produced it (`input`), the action
// hip4 posted and what signing it gave. A port passes when it builds `action` from
// `coreInput` and signing `action` gives `actionHash` and `signature`.
//
// Writes vectors/l1-actions.json, vectors/user-signed.json and vectors/price-format.json.
// With --check, writes to a temporary directory instead and exits 1 if any file differs
// from vectors/.
//
//   npm ci --ignore-scripts && node generate.mjs [--check]

import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import * as hip4 from "@outcome.xyz/hip4";
import { hashTypedData } from "viem";
import { privateKeyToAccount } from "viem/accounts";

const here = import.meta.dirname;
const check = process.argv.includes("--check");
const vectorsDir = path.join(here, "vectors");

const installed = (name) =>
  JSON.parse(fs.readFileSync(path.join(here, "node_modules", name, "package.json"), "utf8")).version;
const SDK_VERSION = installed("@outcome.xyz/hip4");
const VIEM_VERSION = installed("viem");
if (SDK_VERSION !== "1.4.0") throw new Error(`expected @outcome.xyz/hip4 1.4.0, found ${SDK_VERSION}`);
if (VIEM_VERSION !== "2.48.1") throw new Error(`expected viem 2.48.1, found ${VIEM_VERSION}`);

// Throwaway keys, the same as the Python vectors. Never fund these.
const USER_KEY = "0x" + "11".repeat(32);
const AGENT_KEY = "0x" + "22".repeat(32);
const user = privateKeyToAccount(USER_KEY);
const agent = privateKeyToAccount(AGENT_KEY);

// The builder and sub-builders of the Python vectors, so equal inputs can be paired.
const BUILDER = "0xab5dbc057628bc18523c4cdfc0e1e2ebdbecb704";
const SUBS = [
  "0x1563915e194d8cfba1943570603f7606a3115508",
  "0x19e7e376e7c213b7e7e7e46cc70a5dd086daff2a",
  "0x00000000000000000000000000000000000000aa",
  "0x7e5f4552091a69125d5dfcb7b8c2659029395bdf",
  "0x2b5ad5c4795c026514f8317c7a215e218dccd6cf",
];
const FIVE_SHARES = [10_000, 15_000, 20_000, 25_000, 30_000];

// Outcome 1480: side coins #14800 (Yes) and #14801 (No).
const OUTCOME = 1480;
const MARKET = String(OUTCOME);
const YES = "#14800";
const NO = "#14801";
const asset = (coin) => hip4.sideAssetId(OUTCOME, coin === YES ? 0 : 1);
// Above 2^32, as real order ids are, so the 64-bit msgpack integer is pinned.
const BIG_OID = "123456789012";
const SMALL_OID = "123456789";

// A fixed clock, so nonces are reproducible. hip4 reads Date.now() once per action.
let clock = 1_794_400_000_000;
Date.now = () => clock++;

// --- The network stub, installed before any adapter exists ---------------------------------

let captured = [];
const json = (body) =>
  new Response(JSON.stringify(body), { status: 200, headers: { "content-type": "application/json" } });
const answer = (body) => {
  const type = body?.action?.type;
  if (type === "order") {
    const statuses = body.action.orders.map((_, i) => ({ resting: { oid: 1000 + i } }));
    return { status: "ok", response: { type: "order", data: { statuses } } };
  }
  if (type === "cancel") {
    const statuses = body.action.cancels.map(() => "success");
    return { status: "ok", response: { type: "cancel", data: { statuses } } };
  }
  return { status: "ok", response: { type: "default" } };
};
globalThis.fetch = async (url, init) => {
  const target = String(url);
  const text = typeof init?.body === "string" ? init.body : "";
  if (target.endsWith("/exchange")) {
    const body = JSON.parse(text);
    captured.push(body);
    return json(answer(body));
  }
  if (target.endsWith("/info")) {
    // An empty or unreadable body names no fixture; it falls through to the error below.
    let type;
    try {
      type = JSON.parse(text).type;
    } catch {
      type = undefined;
    }
    const fixture = path.join(here, "fixtures", `info-${type}.json`);
    if (typeof type === "string" && fs.existsSync(fixture)) {
      return json(JSON.parse(fs.readFileSync(fixture, "utf8")));
    }
  }
  throw new Error(`unexpected network call: ${target} ${text}`);
};

/** Runs `call` and returns the one request it posted to /exchange. */
async function capture(call) {
  captured = [];
  const result = await call();
  if (captured.length !== 1) {
    throw new Error(`expected one exchange request, saw ${captured.length}: ${JSON.stringify(result)}`);
  }
  return captured[0];
}

const hex = (bytes) => "0x" + Buffer.from(bytes).toString("hex");
const network = (isMainnet) => (isMainnet ? "mainnet" : "testnet");

// --- Adapters --------------------------------------------------------------------------------

const adapters = [];
async function adapter(isMainnet, builder) {
  const config = { testnet: !isMainnet, ...builder };
  const created = hip4.createHIP4Adapter(config);
  await created.auth.initAuth(user.address, agent);
  adapters.push(created);
  return { adapter: created, config: builder ?? {} };
}

const TIF = { FAK: "Ioc", GTC: "Gtc", ALO: "Alo" };

/** The core's input for one hip4 order parameter set. */
function coreOrder(params) {
  const isBuy = params.side === "buy";
  const market = params.type === "market";
  return {
    asset: asset(params.outcome),
    isBuy,
    price: market ? (isBuy ? "0.99999" : "0.00001") : params.price,
    size: params.amount,
    reduceOnly: false,
    tif: market ? "FrontendMarket" : TIF[params.timeInForce],
  };
}

function coreBuilder(config) {
  if (config.builderAddress === undefined) return undefined;
  return {
    address: config.builderAddress.toLowerCase(),
    fee: config.builderFee ?? 0,
    subBuilders: (config.subBuilders ?? []).map((s) => ({ address: s.address.toLowerCase(), share: s.share })),
  };
}

function l1Vector(name, isMainnet, input, coreInput, body) {
  const actionHash = hex(hip4.createL1ActionHash({ action: body.action, nonce: body.nonce, vaultAddress: null }));
  const agentDigest = hashTypedData({
    domain: hip4.AGENT_DOMAIN,
    types: hip4.AGENT_TYPES,
    primaryType: "Agent",
    message: { source: isMainnet ? "a" : "b", connectionId: actionHash },
  });
  return {
    name,
    signedBy: "agent",
    isMainnet,
    input,
    coreInput,
    action: body.action,
    nonce: body.nonce,
    vaultAddress: null,
    actionHash,
    agentDigest,
    signature: body.signature,
  };
}

const l1 = [];

async function placeOrder(name, isMainnet, made, params) {
  const body = await capture(async () => {
    const result = await made.adapter.trading.placeOrder(params);
    if (!result.success) throw new Error(`${name}: ${result.error}`);
    return result;
  });
  const coreInput = { kind: "order", orders: [coreOrder(params)] };
  const builder = coreBuilder(made.config);
  if (builder) coreInput.builder = builder;
  l1.push(l1Vector(name, isMainnet, { call: "trading.placeOrder", adapter: made.config, params }, coreInput, body));
}

async function placeOrders(name, isMainnet, made, params) {
  const body = await capture(async () => {
    const result = await made.adapter.trading.placeOrders(params);
    if (!result.success) throw new Error(`${name}: ${JSON.stringify(result)}`);
    return result;
  });
  const coreInput = { kind: "order", orders: params.map(coreOrder) };
  const builder = coreBuilder(made.config);
  if (builder) coreInput.builder = builder;
  l1.push(l1Vector(name, isMainnet, { call: "trading.placeOrders", adapter: made.config, params }, coreInput, body));
}

async function cancelOrder(name, isMainnet, made, params) {
  const body = await capture(async () => {
    // cancelOrder returns the exchange's answer itself, not a { success } wrapper.
    const result = await made.adapter.trading.cancelOrder(params);
    const statuses = result?.response?.data?.statuses ?? [];
    if (result?.status !== "ok" || statuses.length !== params.length || statuses.some((s) => s !== "success")) {
      throw new Error(`${name}: ${JSON.stringify(result)}`);
    }
    return result;
  });
  const coreInput = {
    kind: "cancel",
    cancels: params.map((p) => ({ asset: asset(p.outcome), oid: Number(p.orderId) })),
  };
  l1.push(l1Vector(name, isMainnet, { call: "trading.cancelOrder", params }, coreInput, body));
}

async function modifyOrder(name, isMainnet, made, params) {
  const body = await capture(async () => {
    const result = await made.adapter.trading.modifyOrder(params);
    if (!result.success) throw new Error(`${name}: ${result.error}`);
    return result;
  });
  const coreInput = { kind: "modify", oid: Number(params.orderId), order: coreOrder(params) };
  l1.push(l1Vector(name, isMainnet, { call: "trading.modifyOrder", params }, coreInput, body));
}

async function walletCall(name, isMainnet, made, method, arg, coreInput) {
  const body = await capture(async () => {
    const result = await made.adapter.wallet[method](arg);
    if (!result.success) throw new Error(`${name}: ${result.error}`);
    return result;
  });
  l1.push(l1Vector(name, isMainnet, { call: `wallet.${method}`, args: [arg] }, coreInput, body));
}

const limit = (outcome, side, price, amount, timeInForce, extra = {}) => ({
  marketId: MARKET,
  outcome,
  side,
  type: "limit",
  price,
  amount,
  timeInForce,
  ...extra,
});
const market = (outcome, side, amount) => ({ marketId: MARKET, outcome, side, type: "market", amount });

for (const isMainnet of [true, false]) {
  const net = network(isMainnet);
  const noBuilder = await adapter(isMainnet);
  const fee0 = await adapter(isMainnet, { builderAddress: BUILDER, builderFee: 0 });
  const fee1000 = await adapter(isMainnet, { builderAddress: BUILDER, builderFee: 1000 });
  const oneSub = await adapter(isMainnet, {
    builderAddress: BUILDER,
    builderFee: 10,
    subBuilders: [{ address: SUBS[0], share: 25_000 }],
  });
  const fiveSubs = await adapter(isMainnet, {
    builderAddress: BUILDER,
    builderFee: 10,
    subBuilders: SUBS.map((address, i) => ({ address, share: FIVE_SHARES[i] })),
  });

  // The cases the Python vectors also hold, with the same core input.
  await placeOrder(`FAK buy, builder fee 0 (${net})`, isMainnet, fee0, limit(YES, "buy", "0.2484", "25", "FAK"));
  await placeOrder(`FAK buy, builder fee 10, one sub-builder (${net})`, isMainnet, oneSub,
    limit(YES, "buy", "0.248449", "25", "FAK"));
  await placeOrder(`FAK sell, no builder (${net})`, isMainnet, noBuilder, limit(NO, "sell", "0.31250", "40", "FAK"));
  await placeOrder(`GTC buy (${net})`, isMainnet, noBuilder, limit(YES, "buy", "0.21", "150", "GTC"));
  await placeOrder(`ALO sell (${net})`, isMainnet, noBuilder, limit(NO, "sell", "0.78", "12.5", "ALO"));
  await placeOrder(`market buy, FrontendMarket at 0.99999 (${net})`, isMainnet, fee0, market(YES, "buy", "10"));
  await placeOrder(`market sell, FrontendMarket at 0.00001 (${net})`, isMainnet, fee0, market(YES, "sell", "10"));
  await placeOrders(`two-order batch (${net})`, isMainnet, noBuilder, [
    limit(YES, "buy", "0.4", "10", "GTC"),
    limit(NO, "buy", "0.55", "10", "GTC"),
  ]);
  await placeOrder(`FAK buy, five sub-builders summing to 100,000 (${net})`, isMainnet, fiveSubs,
    limit(YES, "buy", "0.3", "30", "FAK"));
  await cancelOrder(`cancel one (${net})`, isMainnet, noBuilder, [{ marketId: MARKET, orderId: SMALL_OID, outcome: YES }]);
  await cancelOrder(`cancel two (${net})`, isMainnet, noBuilder, [
    { marketId: MARKET, orderId: SMALL_OID, outcome: YES },
    { marketId: MARKET, orderId: "123456790", outcome: NO },
  ]);
  await cancelOrder(`cancel order id above 2^32 (${net})`, isMainnet, noBuilder,
    [{ marketId: MARKET, orderId: BIG_OID, outcome: YES }]);
  await modifyOrder(`modify (${net})`, isMainnet, noBuilder,
    { ...limit(YES, "buy", "0.210000", "150", "GTC"), orderId: SMALL_OID });
  await modifyOrder(`modify order id above 2^32 (${net})`, isMainnet, noBuilder,
    { ...limit(NO, "sell", "0.45", "8", "ALO"), orderId: BIG_OID });
  await walletCall(`setReferrer (${net})`, isMainnet, noBuilder, "setReferrer", "OUTCOME",
    { kind: "setReferrer", code: "OUTCOME" });
  await walletCall(`agentSetAbstraction (${net})`, isMainnet, noBuilder, "agentSetAbstraction", "u",
    { kind: "agentSetAbstraction", abstraction: "u" });

  // hip4 only: its price rounding on the wire, the largest fee, and sub-dollar orders
  // hip4 would refuse locally without skipMinNotionalCheck.
  await placeOrder(`FAK buy, builder fee 1000 (${net})`, isMainnet, fee1000, limit(YES, "buy", "0.2484", "25", "FAK"));
  await placeOrder(`GTC buy at a price that rounds (${net})`, isMainnet, noBuilder,
    limit(YES, "buy", "0.123456789", "33", "GTC"));
  await placeOrder(`GTC buy at 0.0123456, under $1 (${net})`, isMainnet, noBuilder,
    limit(YES, "buy", "0.0123456", "10", "GTC", { skipMinNotionalCheck: true }));
  await placeOrder(`GTC buy at 0.00123456, under $1 (${net})`, isMainnet, noBuilder,
    limit(YES, "buy", "0.00123456", "10", "GTC", { skipMinNotionalCheck: true }));
  await placeOrder(`GTC sell at 0.999995, rounds to 1 (${net})`, isMainnet, noBuilder,
    limit(NO, "sell", "0.999995", "5", "GTC"));
}

// --- Approvals, signed by the user's wallet ---------------------------------------------------

const userSigned = [];

async function userSignedVector(name, isMainnet, input, coreInput, typedData, submit) {
  const signatureHex = await user.signTypedData(typedData);
  const request = await capture(async () => {
    const result = await submit(signatureHex);
    if (!result.success) throw new Error(`${name}: ${result.error}`);
    return result;
  });
  userSigned.push({
    name,
    signedBy: "user",
    isMainnet,
    input,
    coreInput,
    typedData,
    signatureHex,
    request,
    action: request.action,
    digest: hashTypedData(typedData),
    signature: request.signature,
  });
}

async function approveAgent(isMainnet, agentName, nonce) {
  const typedData = hip4.getAgentApprovalTypedData(agent.address, agentName, nonce, isMainnet);
  await userSignedVector(
    `approveAgent ${agentName} nonce ${nonce} (${network(isMainnet)})`,
    isMainnet,
    { call: "submitAgentApproval", args: [agent.address, agentName, nonce, isMainnet] },
    { kind: "approveAgent", agentAddress: agent.address.toLowerCase(), agentName, nonce },
    typedData,
    (signature) => hip4.submitAgentApproval(signature, agent.address, agentName, nonce, isMainnet),
  );
}

async function approveBuilderFee(isMainnet, maxFeeRate, nonce) {
  const typedData = hip4.getBuilderFeeApprovalTypedData(BUILDER, maxFeeRate, nonce, isMainnet);
  await userSignedVector(
    `approveBuilderFee ${maxFeeRate} nonce ${nonce} (${network(isMainnet)})`,
    isMainnet,
    { call: "submitBuilderFeeApproval", args: [BUILDER, maxFeeRate, nonce, isMainnet] },
    { kind: "approveBuilderFee", builderAddress: BUILDER, maxFeeRate, nonce },
    typedData,
    (signature) => hip4.submitBuilderFeeApproval(signature, BUILDER, maxFeeRate, nonce, isMainnet),
  );
}

for (const isMainnet of [true, false]) {
  await approveAgent(isMainnet, "Outcome-1a2b3c4d", Date.now());
  await approveBuilderFee(isMainnet, "1%", Date.now());
  // The fixed inputs the Python vectors also hold.
  await approveAgent(isMainnet, "Outcome-1a2b3c4d", 1);
  await approveAgent(isMainnet, "Outcome valid_until 1767225600000", 1_733_212_800_000);
  await approveBuilderFee(isMainnet, "1%", 1);
  await approveBuilderFee(isMainnet, "0.1%", 1_733_212_800_000);
}

for (const made of adapters) made.destroy();

// --- Price text --------------------------------------------------------------------------------

const PRICES = [
  // The core's own unit-test list.
  "0.5", "0.2484", "0.71392", "0.123456", "0.123455", "0.123445", "0.0123456", "0.00456", "0.00012345",
  "0.99994", "0.500", "1.234567", "12345.67", "123456", "0", "0.0", "00.5", ".5", "1.0",
  "0.21600000000000003", "0.05001",
  // Rounding to the edges.
  "0.000004", "0.0000049999", "0.000005", "0.00001", "0.999994", "0.999995", "0.999996", "0.99999",
  // Half-way ties, below and at or above 1.
  "0.000015", "0.000025", "0.123465", "0.499995", "0.500005", "1.00005", "1.23455", "9.99995", "99999.5",
  "12344.5", "12345.5",
  // At or above 1.
  "1", "1.5", "10", "99999", "100000", "123454", "1234567", "999995",
  // The other prices the vectors place.
  "0.123456789", "0.00123456", "0.248449", "0.31250", "0.210000",
];
const STRIP = ["0.5000", "10.00", "3", "100", "0.0", "1.10", "100.000", "0.", "1.", "0.050", "1.0001", "", ".0"];

const priceFormat = {
  vectors: PRICES.map((price) => ({ price, formatted: hip4.formatOutcomePrice(price) })),
  stripZeros: STRIP.map((input) => ({ input, output: hip4.stripZeros(input) })),
};

// --- Write ---------------------------------------------------------------------------------------

const header = {
  generatedBy: "trading/tests/parity/hip4/generate.mjs",
  regenerateWith: "just vectors-hip4-update",
  sdk: SDK_VERSION,
  viem: VIEM_VERSION,
  note: "Generated offline: no request leaves the machine. Keys are throwaway test keys; never fund them. Do not edit by hand.",
  keys: {
    userPrivateKey: USER_KEY,
    userAddress: user.address,
    agentPrivateKey: AGENT_KEY,
    agentAddress: agent.address,
  },
  builderAddress: BUILDER,
};

// typedData holds the nonce as a BigInt; every one fits a JSON number exactly.
const plain = (_, value) => {
  if (typeof value !== "bigint") return value;
  if (value > BigInt(Number.MAX_SAFE_INTEGER)) throw new Error(`integer too large for JSON: ${value}`);
  return Number(value);
};
const files = {
  "l1-actions.json": { ...header, vectors: l1 },
  "user-signed.json": { ...header, vectors: userSigned },
  "price-format.json": { ...header, ...priceFormat },
};

const outDir = check ? fs.mkdtempSync(path.join(os.tmpdir(), "hip4-vectors-")) : vectorsDir;
fs.mkdirSync(outDir, { recursive: true });
let drifted = false;
for (const [file, content] of Object.entries(files)) {
  const text = JSON.stringify(content, plain, 2) + "\n";
  fs.writeFileSync(path.join(outDir, file), text);
  if (check) {
    const committed = path.join(vectorsDir, file);
    const same = fs.existsSync(committed) && fs.readFileSync(committed, "utf8") === text;
    if (same) {
      console.log(`ok       ${file} matches hip4 ${SDK_VERSION}`);
    } else {
      console.error(`drifted  ${file} differs from hip4 ${SDK_VERSION}; fresh copy: ${path.join(outDir, file)}`);
      drifted = true;
    }
  } else {
    console.log(`updated  ${file}`);
  }
}
console.log(`l1 ${l1.length}, userSigned ${userSigned.length}, prices ${PRICES.length}, stripZeros ${STRIP.length}`);
if (check && !drifted) fs.rmSync(outDir, { recursive: true });
process.exit(drifted ? 1 : 0);
