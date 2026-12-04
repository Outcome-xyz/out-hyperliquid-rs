// Run with the pinned SDK entry point and, optionally, a saved portfolio snapshot.
const fs = require("node:fs");
const path = require("node:path");
const sdk = require(process.argv[2]);
const { HIP4AccountAdapter } = require(path.join(path.dirname(require.resolve(process.argv[2])), "adapter/hyperliquid/account.js"));
const { meta, templates } = require("../../../core/tests/parity/events.json");
const bal = (coin, total, entryNtl) => ({ coin, total, hold: "0", entryNtl });
const fill = (coin, tid, side) => ({coin, tid, side, oid: 20, time: 100, px: "0.68", sz: "2.5", fee: "0.01", feeToken:"USDC"});
async function main() {
  const snapshot = process.argv[3] ? JSON.parse(fs.readFileSync(process.argv[3], "utf8")) : {
    meta, templates, mids: {"#30":"0.68","@3":"0.7"},
    balances:[bal("USDC","10","0"),bal("+30","2.5","1"),bal("@3","1","0.1"),bal("#991","3","1"),bal("+31","0","0")],
    fills:[fill("BTC",1,"B"),fill("+30",2,"B"),fill("#991",3,"A")],
  };
  const client = {
    fetchSpotClearinghouseState: async () => ({balances:snapshot.balances}), fetchAllMids: async () => snapshot.mids,
    fetchOutcomeMeta: async () => snapshot.meta, fetchOutcomeTemplates: async () => snapshot.templates,
    fetchUserFillsByTime: async () => snapshot.fills,
  };
  const events = new sdk.HIP4EventAdapter(client);
  const account = new HIP4AccountAdapter(client,events,events.getSideNameResolver(),events.getParsedSideNameResolver());
  const positions = await account.fetchPositions("unused");
  const activity = await account.fetchActivity("unused");
  console.log(JSON.stringify({snapshot,positions,activity},null,2));
}
main().catch(e=>{ console.error(e); process.exitCode=1; });
