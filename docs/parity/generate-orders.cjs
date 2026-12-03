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

async function main() {
  const vectors = await Promise.all(cases.map(vector));
  const market = await Promise.all([
    ["buyFull", undefined, { filled: { oid, totalSz: "20", avgPx: "0.50" } }, { type: "market", side: "buy", price: undefined }],
    ["sellPartial", undefined, { filled: { oid, totalSz: "7", avgPx: "0.48" } }, { type: "market", side: "sell", price: undefined }],
    ["unmatched", undefined, { error: "Market order could not immediately match" }, { type: "market", side: "buy", price: undefined }],
  ].map(vector));
  const schedules = await Promise.all([1800000060000, 1800000120000, null].map((time, i) => scheduleVector(time, 1800000000000 + i)));
  console.log(JSON.stringify({ nonce, clientId, vectors, market, modify: await modifyVector(), batchModify: batchModifyVector(), schedules }, null, 2));
}
main().catch(error => { console.error(error); process.exitCode = 1; });
