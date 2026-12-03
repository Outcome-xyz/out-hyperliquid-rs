// Run with the pinned SDK entry point. Optionally pass saved outcomeMeta and outcomeTemplates JSON.
const { readFileSync } = require("node:fs");
const { HIP4EventAdapter } = require(process.argv[2]);
const read = path => JSON.parse(readFileSync(path, "utf8"));

function sample() {
  const outcome = (outcome, name, description, sides = ["Yes", "No"]) =>
    ({ outcome, name, description, sideSpecs: sides.map(name => ({ name })) });
  const templates = [{ id: "race", role: "question", name: "{team} by {end}?", description: "",
    keywords: [["team", "string"], ["end", "dateTime"]] }];
  const meta = {
    questions: [
      { question: 1, name: "template:race", description: "team:Falcons|end:20260102-0130", namedOutcomes: [3, 98], settledNamedOutcomes: [98], fallbackOutcome: 2 },
      { question: 9, name: "Finished", description: "", namedOutcomes: [9], settledNamedOutcomes: [9] },
    ],
    outcomes: [
      outcome(1, "Recurring", "class:priceBinary|underlying:BTC|expiry:20260102|targetPrice:90000|period:1d"),
      outcome(2, "template:fallback", "", ["template:Yes", "No"]),
      outcome(3, "Falcons", "home"), outcome(4, "Custom market", "Falcons playoff"),
      outcome(7, "Recurring", "unstructured"), outcome(9, "Finished market", ""),
    ],
  };
  return { meta, templates };
}

async function main() {
  const { meta, templates } = process.argv[3] ? { meta: read(process.argv[3]), templates: read(process.argv[4]) } : sample();
  const adapter = new HIP4EventAdapter({ fetchOutcomeMeta: async () => meta,
    fetchOutcomeTemplates: async () => templates, fetchAllMids: async () => ({}) });
  const events = (await adapter.fetchEvents({limit: Number.MAX_SAFE_INTEGER})).map(e => ({
    id: e.id, title: e.title, display_title: e.parsedTitle, description: e.description, category: e.category,
    active: e.status === "active", markets: e.markets.map(m => ({ outcome: Number(m.id), name: m.parsedQuestion,
      sides: m.outcomes.map(s => ({name:s.parsedName,coin:s.tokenId})) })),
  }));
  const pages = [];
  for (const params of [{}, {category:"recurring"}, {active:true}, {query:"FaLcOnS"}, {category:"custom", active:true,offset:1,limit:2}, {limit:0}]) {
    const matches = await adapter.fetchEvents(params);
    pages.push({params, ids: matches.map(e => e.id)});
  }
  const categories = (await adapter.fetchCategories()).map(c => c.id);
  console.log(JSON.stringify({meta, templates, events, pages, categories}, null, 2));
}
main().catch(error => { console.error(error); process.exitCode = 1; });
