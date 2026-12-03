// Run with the CommonJS entry point of the pinned SDK.
const path = require("node:path");
const { HIP4MarketDataAdapter } = require(path.join(path.dirname(require.resolve(process.argv[2])), "adapter/hyperliquid/market-data.js"));
async function main() {
  let request;
  const subscriptions = [];
  const mids = { "#70": "0.53125", "#71": "0.469", "#80": "0" };
  const candles = [{ t: 3600000, T: 7199999, s: "#70", i: "1h", o: "0.50", h: "0.53", l: "0.48", c: "0.51", v: "12.5", n: 3 }];
  const client = {
    fetchAllMids: async () => mids,
    fetchCandleSnapshot: async (...args) => { request = args; return candles; },
    subscribe(sub, callback, options) { subscriptions.push({ sub, channel: options?.responseChannel ?? sub.type }); return () => {}; },
  };
  const market = new HIP4MarketDataAdapter(client);
  const prices = [];
  for (const id of ["7","8","9"]) prices.push((await market.fetchPrice(id)).outcomes.map(side=>side.midpoint));
  const chart = await market.fetchCandles("7","1h",0,7200000);
  market.subscribePrice("7",()=>{}); market.subscribeAllMids(()=>{});
  market.subscribeActiveAssetCtx("#70",()=>{}); market.subscribePerpAssetCtx("BTC",()=>{});
  market.subscribeSpotAssetCtxs(()=>{});
  const events = new (require(process.argv[2]).HIP4EventAdapter)(client);
  events.subscribeOutcomeMetaUpdates(()=>{});
  console.log(JSON.stringify({mids,prices,candles,request,chart,subscriptions},null,2));
}
main().catch(e=>{console.error(e);process.exitCode=1;});
