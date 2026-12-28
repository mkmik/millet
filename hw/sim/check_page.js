// mview --html ... | node check_page.js: does the page's picture of a run agree with the run?
//
// The page works out by itself which value each operation reads, where it came from, what memory holds and
// which lines are in the cache. This holds that against what the traces say.
const fs = require('fs'), assert = require('assert');
const html = fs.readFileSync(0, 'utf8');
const part = id => html.match(new RegExp(`<script id="?${id}"?[^>]*>([^]*?)</script>`))[1];
const model = new Function(part('model') + '\nreturn model;')();
const D = JSON.parse(part('data')), M = model(D, part('clocks'));
const u = v => BigInt.asUintN(64, BigInt(v));
const calc = {add: (a, b) => a + b, sub: (a, b) => a - b, and: (a, b) => a & b, or: (a, b) => a | b, xor: (a, b) => a ^ b,
              mul: (a, b) => a * b, eq: (a, b) => a === b ? 1n : 0n, ne: (a, b) => a !== b ? 1n : 0n, ltu: (a, b) => a < b ? 1n : 0n,
              divu: (a, b) => a / b, shr: (a, b) => a >> (b & 63n)};
const seen = {ops: 0, loads: 0, hits: 0, fills: 0, thrown: 0};
let done = 0;
for (let id = 1; id <= M.ids; id++) {
  const n = M.n[id];
  if (n < 0) { seen.thrown++; continue; }
  done++;
  assert.equal(M.pc[id], M.R[n][2], `bundle ${n}: the pipeline and msim ran different ones`);
}
assert.equal(done, M.N, 'every bundle msim ran came out of the pipeline');
// a unit works on an operation in one clock, however long the bundle has to stay in that stage
const work = new Map();
for (let t = 0; t < M.T; t++) for (let s = 0; s < M.U; s++) if (M.un[t] >> s & 1) { const k = M.at[M.X][t] * M.U + s; work.set(k, (work.get(k) || 0) + 1); }
for (let n = 0; n < M.N; n++) for (let s = 0; s < M.U; s++) {
  const o = M.op(n, s), k = work.get(M.id[n] * M.U + s) || 0;
  assert(k === (o ? 1 : 0) || o && o.m === 'retire', `bundle ${n}: ${o ? o.t : 'nothing'} in slot ${s} took ${k} clocks`);
}
const S = M.state();
for (let n = 0; n < M.N; n++) {
  for (const b of M.belt(n)) if (b.live) {
    // a list may name an empty place, which gives a None
    assert(b.from >= 0 || b.tag === 1, `bundle ${n}: nobody made b${b.pos}`);
    if (b.from < 0) continue;
    const o = M.op(b.from, b.slot);
    if (o.n?.[1] || /^(retire|calli?)$/.test(o.m)) continue;
    const r = M.result(b.from, b.slot);
    assert(r && u(r.v) === u(b.v) && r.tag === b.tag, `bundle ${n}: b${b.pos} is not what bundle ${b.from} made`);
  }
  for (let s = 0; s < M.U; s++) {
    const o = M.op(n, s), r = o && M.result(n, s);
    if (!r || r.tag) continue;
    const a = M.reads(n, s);
    if (a.some(v => v.tag)) continue;
    if (calc[o.m]) { assert.equal(u(calc[o.m](...a.map(v => u(v.v)))), u(r.v), `bundle ${n}: ${o.t}`); seen.ops++; }
    if (o.m === 'load') {
      S.seek((M.mem.get(M.id[n]) || [M.x(n)])[0]);
      let v = 0n;
      for (let i = 0; i < o.b; i++) v |= BigInt(S.get(M.addr(n, s) + BigInt(i))) << BigInt(8 * i);
      assert.equal(v, BigInt.asUintN(8 * o.b, u(r.v)), `bundle ${n}: ${o.t}`);
      seen.loads++;
    }
  }
}
// the hardware found a line in the cache: the page must have it there too
S.reset();
const line = M.mach.cache && M.mach.cache.line;
for (const e of M.ev) {
  if (e[1] === 'm' && e[6] === 1) {
    S.seek(e[0] - 1);
    const a = Math.floor(Number(e[4]) / line);
    assert.equal(S.tag[a % S.tag.length], a * line, `clock ${e[0]}: that line is not in the page's cache`);
    seen.hits++;
  }
  if (e[1] === 'l') seen.fills++;
}
if (M.T) S.seek(M.T - 1);
console.log(`ok   ${D.title}: ${M.T} clocks, ${M.N} bundles, ${seen.thrown} thrown away; ${seen.ops} results, ${seen.loads} loads, ${seen.hits} hits, ${seen.fills} lines agree`);
