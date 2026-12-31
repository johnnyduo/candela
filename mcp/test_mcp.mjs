import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import readline from 'node:readline';

const proc = spawn('node', ['mcp/server.mjs'], { stdio: ['pipe', 'pipe', 'inherit'] });
const rl = readline.createInterface({ input: proc.stdout });
const pending = new Map();
const nullQueue = [];
let nextId = 1;

rl.on('line', (line) => {
  const msg = JSON.parse(line);
  if (msg.id === null) {
    const res = nullQueue.shift();
    if (res) res(msg);
    return;
  }
  const res = pending.get(msg.id);
  if (res) {
    pending.delete(msg.id);
    res(msg);
  }
});

function call(method, params = {}) {
  const id = nextId++;
  return new Promise((resolve) => {
    pending.set(id, resolve);
    proc.stdin.write(JSON.stringify({ jsonrpc: '2.0', id, method, params }) + '\n');
  });
}

function sendRawExpectNull(rawLine) {
  return new Promise((resolve) => {
    nullQueue.push(resolve);
    proc.stdin.write(rawLine + '\n');
  });
}

function parseTool(resp) {
  assert.ok(!resp.error, `unexpected RPC error: ${JSON.stringify(resp.error)}`);
  return JSON.parse(resp.result.content[0].text);
}

const init = await call('initialize', { protocolVersion: '2024-11-05', clientInfo: { name: 'test', version: '1' } });
assert.equal(init.result.serverInfo.name, 'tcs1-mcp');
assert.equal(init.result.serverInfo.version, '1.1.0');

const pong = await call('ping');
assert.deepEqual(pong.result, {});

const tools = await call('tools/list');
assert.equal(tools.result.tools.length, 8);

const resources = await call('resources/list');
assert.equal(resources.result.resources.length, 2);

const prompts = await call('prompts/list');
assert.equal(prompts.result.prompts.length, 2);

const bars = Array.from({ length: 40 }, (_, i) => {
  const o = 100 + i * 0.4;
  const c = o + (i % 2 === 0 ? 1.2 : -0.7);
  return { open: o, high: Math.max(o, c) + 0.5, low: Math.min(o, c) - 0.5, close: c, volume: 12000 + i * 350 };
});

// 1. tcs_encode_candles
const enc = parseTool(await call('tools/call', { name: 'tcs_encode_candles', arguments: { bars } }));
assert.equal(enc.tokens.length, 40);

// 2. tcs_decode_tokens
const dec = parseTool(await call('tools/call', { name: 'tcs_decode_tokens', arguments: { tokens: enc.tokens, anchor: enc.anchor, tier: 2 } }));
assert.equal(dec.arbitrage_violations, 0);
assert.equal(dec.bars.length, 40);

// 3. tcs_convert_chart (raw + echarts)
const convRaw = parseTool(await call('tools/call', { name: 'tcs_convert_chart', arguments: { bars, chart_type: 1, format: 'raw' } }));
assert.equal(convRaw.count, 40);
const convEc = parseTool(await call('tools/call', { name: 'tcs_convert_chart', arguments: { bars, chart_type: 0, format: 'echarts' } }));
assert.equal(convEc.format, 'echarts');
assert.equal(convEc.data[0].length, 6);

// 4. tcs_aggregate_timeframe
const agg = parseTool(await call('tools/call', { name: 'tcs_aggregate_timeframe', arguments: { bars, factor: 5 } }));
assert.equal(agg.count, 8);

// 5. tcs_forecast_probabilistic (full quantile fan + pred_volatility)
const fc = parseTool(await call('tools/call', { name: 'tcs_forecast_probabilistic', arguments: { bars, horizon: 8, num_paths: 64 } }));
assert.equal(fc.median.length, 8);
assert.equal(fc.p25.length, 8);
assert.equal(fc.p75.length, 8);
assert.equal(fc.pred_volatility.length, 8);
assert.ok(fc.cvar95_pct >= fc.var95_pct);

// 6. tcs_backtest_matrix
const bt = parseTool(await call('tools/call', { name: 'tcs_backtest_matrix', arguments: { bars, num_strats: 16, cost_bps: 2.0 } }));
assert.equal(bt.strategies, 16);
assert.ok(Number.isFinite(bt.median_sharpe));

// 7. tcs_inspect_token
const insp = parseTool(await call('tools/call', { name: 'tcs_inspect_token', arguments: { token_hex: enc.tokens[0] } }));
assert.ok(insp.canonical.u >= 0 && insp.canonical.d >= 0);

// 8. tcs_benchmark_competitors
const bench = parseTool(await call('tools/call', { name: 'tcs_benchmark_competitors', arguments: { regime: 1, n: 500 } }));
assert.equal(bench.results.length, 6);
assert.equal(bench.results[2].method, 'bsq_20b_proxy');

// Both resources + unknown resource (-32002)
const resSpec = await call('resources/read', { uri: 'tcs://spec/tcs1' });
assert.ok(resSpec.result.contents[0].text.includes('TCS-1'));
const resBench = await call('resources/read', { uri: 'tcs://benchmarks/results' });
assert.ok(JSON.parse(resBench.result.contents[0].text).version);
const badRes = await call('resources/read', { uri: 'tcs://unknown/item' });
assert.equal(badRes.error.code, -32002);

// Both prompts distinct + unknown prompt (-32602)
const p1 = await call('prompts/get', { name: 'analyze-market-tokens', arguments: { asset: 'BTCUSD' } });
assert.ok(p1.result.messages[0].content.text.includes('BTCUSD'));
const p2 = await call('prompts/get', { name: 'design-quant-backtest', arguments: { horizon: '15m' } });
assert.ok(p2.result.messages[0].content.text.includes('15m'));
assert.notEqual(p1.result.messages[0].content.text, p2.result.messages[0].content.text);
const badPrompt = await call('prompts/get', { name: 'no-such-prompt' });
assert.equal(badPrompt.error.code, -32602);

// Error paths: parse error (-32700), invalid request (-32600), unknown method (-32601), invalid params (-32602)
const parseErr = await sendRawExpectNull('{bad json');
assert.equal(parseErr.error.code, -32700);
const nullReq = await sendRawExpectNull('null');
assert.equal(nullReq.error.code, -32600);

const badMethod = await call('nonexistent/method');
assert.equal(badMethod.error.code, -32601);

const badBars = await call('tools/call', { name: 'tcs_encode_candles', arguments: { bars: [] } });
assert.equal(badBars.error.code, -32602);

const badHex = await call('tools/call', { name: 'tcs_inspect_token', arguments: { token_hex: 'not-hex!!' } });
assert.equal(badHex.error.code, -32602);

const badFactor = await call('tools/call', { name: 'tcs_aggregate_timeframe', arguments: { bars, factor: 0 } });
assert.equal(badFactor.error.code, -32602);

const badTier = await call('tools/call', { name: 'tcs_decode_tokens', arguments: { tokens: enc.tokens, anchor: enc.anchor, tier: 9 } });
assert.equal(badTier.error.code, -32602);

const badBt = await call('tools/call', { name: 'tcs_backtest_matrix', arguments: { bars: [bars[0]], num_strats: 4 } });
assert.equal(badBt.error.code, -32602);

proc.stdin.end();
proc.kill();
console.log(`MCP E2E OK | 8/8 tools · 2/2 resources · 2/2 prompts · JSON-RPC -32700/-32600/-32601/-32602/-32002 verified | T2 RMSE=${bench.results[1].rmse_bps} bps vs BSQ proxy=${bench.results[2].rmse_bps} bps`);
