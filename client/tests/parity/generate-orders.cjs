// Run against the compiled CommonJS entry point of the pinned TypeScript SDK.
const { HIP4TradingAdapter, bytesToHex, createL1ActionHash } = require(process.argv[2]);
const nonce = 1;
const clientId = "0x" + "03".repeat(16);
const oid = 66405125062;
const source = { marketId: "27590", outcome: "#275900", side: "buy", type: "limit", amount: "20", price: "0.51" };
const cases = [
  ["default", undefined, { filled: { oid, totalSz: "13.0", avgPx: "0.51" } }],
  ["immediateOrCancel", "FAK", { filled: { oid, totalSz: "13.0", avgPx: "0.51" } }],
  ["postOnlyReject", "ALO", { error: "Post only order would have immediately matched" }],
  ["postOnlyRest", "ALO", { resting: { oid } }],
];

async function vector([name, timeInForce, status, params = {}]) {
  const response = { status: "ok", response: { type: "order", data: { statuses: [status] } } };
  let action;
  const client = {
    testnet: true, log() {},
    placeOrder(request) { action = request; return response; },
  };
  // No network or private key. The adapter only requires a structurally valid signature.
  const signer = { signTypedData: async () => ({ r: "0x1", s: "0x1", v: 27 }) };
  const trading = new HIP4TradingAdapter(client, { getSigner: () => signer });
  const result = await trading.placeOrder({ ...source, timeInForce, ...params });
  if (!action) throw Error(JSON.stringify(result));
  // The TS high-level builder omits c; Rust requires a client ID for reconciliation.
  action.orders[0].c = clientId;
  return { name, action, connectionId: bytesToHex(createL1ActionHash({ action, nonce })), response, typescriptResult: result };
}

async function modifyVector() {
  const response = { status: "ok", response: { type: "order", data: { statuses: [{ resting: { oid: oid + 1 } }] } } };
  let action;
  const client = {
    testnet: true, log() {},
    modifyOrder(request) { action = request; return response; },
  };
  const signer = { signTypedData: async () => ({ r: "0x1", s: "0x1", v: 27 }) };
  const trading = new HIP4TradingAdapter(client, { getSigner: () => signer });
  const result = await trading.modifyOrder({ ...source, orderId: String(oid), price: "0.49", amount: "21", timeInForce: "ALO" });
  if (!action) throw Error(JSON.stringify(result));
  action.order.c = clientId;
  return { action, connectionId: bytesToHex(createL1ActionHash({ action, nonce })), response, typescriptResult: result };
}

function batchModifyVector() {
  const { sortBatchModifyAction } = require(require("node:path").join(
    require("node:path").dirname(require.resolve(process.argv[2])), "adapter/hyperliquid/signing.js"));
  const modifies = [0, 1].map(i => ({
    oid: oid + i,
    order: { c: "0x" + (i ? "05" : "04").repeat(16), t: { limit: { tif: "Alo" } },
      r: false, s: i ? "22" : "21", p: i ? "0.47" : "0.49", b: true, a: 100275900 },
  }));
  const action = sortBatchModifyAction({ type: "batchModify", modifies });
  return { action, connectionId: bytesToHex(createL1ActionHash({ action, nonce })) };
}

async function scheduleVector(time, nonce) {
  let tsAction;
  const client = {
    testnet: true, log() {},
    submitUserSignedAction(request) { tsAction = request; return { status: "ok", response: { type: "default" } }; },
  };
  const signer = { signTypedData: async () => ({ r: "0x1", s: "0x1", v: 27 }) };
  const result = await new HIP4TradingAdapter(client, { getSigner: () => signer }).scheduleCancel(time);
  if (!result.success || !tsAction) throw Error(JSON.stringify(result));
  // The documented exchange clear action omits time; TS 1.4.0 supplies null.
  const action = time === null ? { type: tsAction.type } : tsAction;
  return { nonce, deadline: time, action, connectionId: bytesToHex(createL1ActionHash({ action, nonce })) };
}

async function sizingVector() {
  let action;
  const statuses = [{ filled: { oid, totalSz: "2.5", avgPx: "0.5" } }, { resting: { oid: oid+1 } }];
  const client = { testnet: true, log() {}, placeOrder(request) {
    action = request;
    return { status: "ok", response: { type: "order", data: { statuses } } };
  }};
  const signer = { signTypedData: async () => ({ r: "0x1", s: "0x1", v: 27 }) };
  const trading = new HIP4TradingAdapter(client, { getSigner: () => signer }, { minOrderNotional: 1.25 });
  const params = [
    { price: "0.499994", amount: "2.5" },
    { price: "0.499995", amount: "2.5000" },
    { price: "0.75", markPx: 0.75, amount: "4.999" },
    { price: "0.123456", amount: "0.010", skipMinNotionalCheck: true },
  ];
  const result = await trading.placeOrders(params.map(p => ({ ...source, ...p })));
  if (!action || !result.results) throw Error(JSON.stringify(result));
  action.orders.forEach((order, i) => { order.c = "0x" + ["02", "04"][i].repeat(16); });
  return { action, connectionId: bytesToHex(createL1ActionHash({ action, nonce })), statuses,
    accepted: result.results.map(r => r.success) };
}

async function builderVector() {
  const builder = "0x" + "AB".repeat(20);
  let action;
  const client = { testnet: true, log() {}, placeOrder(request) {
    action = request;
    return { status: "ok", response: { type: "order", data: { statuses: [{ resting: { oid } }, { resting: { oid: oid+1 } }] } } };
  }};
  const signer = { signTypedData: async () => ({ r: "0x1", s: "0x1", v: 27 }) };
  const trading = new HIP4TradingAdapter(client, { getSigner: () => signer }, {
    builderAddress: builder, builderFee: 25, subBuilders: [{ address: "0x" + "CD".repeat(20), share: 50000 }],
  });
  const result = await trading.placeOrders([source, { ...source, builderAddress: builder.toLowerCase(), builderFee: 25 }]);
  if (!result.success) throw Error(JSON.stringify(result));
  action.orders.forEach((order, i) => { order.c = "0x" + ["01", "02"][i].repeat(16); });
  return { action, connectionId: bytesToHex(createL1ActionHash({ action, nonce })) };
}

// Encode the fixed-width EIP-712 fields in the typed data supplied by the TS SDK.
function approvalVector(isMainnet) {
  const sdk = require(process.argv[2]);
  const { keccak256 } = require(require("node:path").join(require("node:path").dirname(require.resolve(process.argv[2])), "adapter/hyperliquid/signing.js"));
  const hash = data => Buffer.from(keccak256(Buffer.from(data)));
  const struct = (type, fields, values) => hash(Buffer.concat([
    hash(type + "(" + fields.map(f => f.type + " " + f.name).join(",") + ")"),
    ...fields.map(({ name, type }) => {
      const v = values[name];
      if (type === "string") return hash(v);
      const hex = BigInt(v).toString(16);
      return Buffer.from(hex.padStart(64, "0"), "hex");
    }),
  ]));
  const typed = sdk.getBuilderFeeApprovalTypedData("0x" + "ab".repeat(20), "0.025%", nonce, isMainnet);
  const domain = struct("EIP712Domain", [
    { type: "string", name: "name" }, { type: "string", name: "version" },
    { type: "uint256", name: "chainId" }, { type: "address", name: "verifyingContract" },
  ], typed.domain);
  const message = struct(typed.primaryType, typed.types[typed.primaryType], typed.message);
  return sdk.bytesToHex(hash(Buffer.concat([Buffer.from([25, 1]), domain, message])));
}

async function conversionVector([method, params]) {
  let action;
  const client = {
    testnet: true, log() {},
    submitUserSignedAction(request) { action = request; return { status: "ok" }; },
  };
  const signer = { signTypedData: async () => ({ r: "0x1", s: "0x1", v: 27 }) };
  const adapter = new HIP4TradingAdapter(client, { getSigner: () => signer });
  const result = await adapter[method](params);
  if (!result.success || !action) throw Error(JSON.stringify(result));
  return { action, connectionId: bytesToHex(createL1ActionHash({ action, nonce })) };
}

async function mixedBatchVector() {
  let action;
  const statuses = [{ filled: { oid, totalSz: "1.25", avgPx: "0.51" } }, {resting:{oid:oid+1}}];
  const client = { testnet:true, log() {}, placeOrder(request) {
    action=request; return {status:"ok",response:{type:"order",data:{statuses}}};
  }};
  const signer = {signTypedData: async () => ({r:"0x1",s:"0x1",v:27})};
  const adapter = new HIP4TradingAdapter(client,{getSigner:()=>signer});
  const result = await adapter.placeOrders([
    {...source, type:"market",side:"sell",amount:"2.500"},
    {...source, amount:"1"},
    {...source, timeInForce:"ALO"},
  ]);
  if (!action) throw Error(JSON.stringify(result));
  action.orders.forEach((order,i)=>{order.c="0x"+["01","03"][i].repeat(16)});
  return {action,statuses,accepted:result.results.map(r=>r.success),connectionId:bytesToHex(createL1ActionHash({action,nonce}))};
}

async function main() {
  const vectors = await Promise.all(cases.map(vector));
  const market = await Promise.all([
    ["buyFull", undefined, { filled: { oid, totalSz: "20", avgPx: "0.50" } }, { type: "market", side: "buy", price: undefined }],
    ["sellPartial", undefined, { filled: { oid, totalSz: "7", avgPx: "0.48" } }, { type: "market", side: "sell", price: undefined }],
    ["unmatched", undefined, { error: "Market order could not immediately match" }, { type: "market", side: "buy", price: undefined }],
  ].map(vector));
  const roundedLimits = await Promise.all(["0.999994", "0.999995", "0.999999"].map(async input => {
    const { action, connectionId } = await vector([input, undefined, { resting: { oid } }, { price: input }]);
    return { input, action, connectionId };
  }));
  const conversions = await Promise.all([
    ["splitOutcome", { outcome: 5, amount: "12.500" }],
    ["mergeOutcome", { outcome: 5, amount: "10.000" }],
    ["mergeOutcome", { outcome: 5, amount: null }],
    ["mergeQuestion", { question: 3, amount: "0.010" }],
    ["mergeQuestion", { question: 3, amount: null }],
    ["negateOutcome", { question: 3, outcome: 5, amount: "20" }],
  ].map(conversionVector));
  const schedules = await Promise.all([1800000060000, 1800000120000, null].map((time, i) => scheduleVector(time, 1800000000000 + i)));
  console.log(JSON.stringify({ nonce, clientId, vectors, market, sizing: await sizingVector(), builder: await builderVector(), approvals: { mainnet: approvalVector(true), testnet: approvalVector(false) }, modify: await modifyVector(), batchModify: batchModifyVector(), schedules, conversions, roundedLimits, mixedBatch: await mixedBatchVector() }, null, 2));
}
main().catch(error => { console.error(error); process.exitCode = 1; });
