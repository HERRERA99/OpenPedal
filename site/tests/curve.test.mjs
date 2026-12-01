// Run with: node --test site/tests/
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { PRESETS, spline, deadzone, process, curvePath } from '../js/curve.js';

const close = (a, b, eps = 1e-6) => assert.ok(Math.abs(a - b) < eps, `${a} != ${b}`);

test('presets match crates/openpedal-core/src/curve.rs', () => {
  const rs = readFileSync(new URL('../../crates/openpedal-core/src/curve.rs', import.meta.url), 'utf8');
  const names = { Linear: 'linear', Progressive: 'progressive', Aggressive: 'aggressive', SCurve: 's-curve', BrakeSoftStart: 'brake-soft-start', BrakeLoadCell: 'brake-load-cell', BrakePotentiometer: 'brake-potentiometer', ClutchBite: 'clutch-bite' };
  for (const [variant, key] of Object.entries(names)) {
    const m = rs.match(new RegExp(`Preset::${variant} => &(\\[\\[.*?\\]\\]),`));
    assert.ok(m, `preset ${variant} not found in curve.rs`);
    assert.deepEqual(JSON.parse(m[1]), PRESETS[key], variant);
  }
  assert.equal(Object.keys(PRESETS).length, Object.keys(names).length);
});

test('spline passes through its control points', () => {
  for (const pts of Object.values(PRESETS)) {
    const f = spline(pts);
    for (const [x, y] of pts) close(f(x), y);
  }
  close(spline(PRESETS.progressive)(0.5), 0.3);
  close(spline(PRESETS.linear)(0.37), 0.37);
});

test('every preset is monotone and stays in 0..1', () => {
  for (const [name, pts] of Object.entries(PRESETS)) {
    const f = spline(pts);
    let prev = -1;
    for (let i = 0; i <= 1000; i++) {
      const y = f(i / 1000);
      assert.ok(y >= prev - 1e-9 && y >= 0 && y <= 1, `${name} at ${i / 1000}`);
      prev = y;
    }
  }
});

test('progressive is below and aggressive above linear', () => {
  assert.ok(spline(PRESETS.progressive)(0.4) < 0.4);
  assert.ok(spline(PRESETS.aggressive)(0.4) > 0.4);
});

test('dead zones follow config.rs', () => {
  close(deadzone(0.02, 0.05, 0.05), 0);
  close(deadzone(0.5, 0.1, 0.1), 0.5);
  close(deadzone(0.97, 0.05, 0.05), 1);
  assert.equal(deadzone(0.6, 0.5, 0.5), 1, 'degenerate zones act as a step');
  assert.equal(deadzone(0.4, 0.5, 0.5), 0);
});

test('process chains dead zone then curve', () => {
  close(process(0.5, { preset: 'progressive' }), 0.3);
  close(process(0.03, { preset: 'linear', lower: 0.04 }), 0);
  close(process(1, { preset: 'brake-soft-start', lower: 0.03, upper: 0.02 }), 1);
  close(process(0.5, { preset: 'unknown' }), 0.5, 1e-9);
});

test('curvePath spans the box with y up', () => {
  const d = curvePath('linear', 200, 4);
  assert.equal(d, 'M0.00 200.00 L50.00 150.00 L100.00 100.00 L150.00 50.00 L200.00 0.00');
});
