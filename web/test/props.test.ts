import { deepStrictEqual, ok, strictEqual } from "node:assert/strict";
import { test } from "node:test";
import fc from "fast-check";
import {
  allocateMinor,
  canEditDocument,
  formatMinor,
  isTerminalDocument,
  isValidCurrency,
  isValidDate,
  isValidPeriod,
  negatePostingLines,
  parseMinor,
  postingImbalance,
  saleSign,
  salesTotals,
  transitionDocument,
} from "../src/index.ts";
import type { DocumentAction, DocumentState, SaleKind } from "../src/index.ts";

const SEED = 20261211;
const placesArb = fc.integer({ min: 0, max: 4 });
const minorArb = fc.bigInt({ min: -10_000_000_000n, max: 10_000_000_000n });
const posMinorArb = fc.bigInt({ min: 1n, max: 10_000_000n });
const nonNegMinorArb = fc.bigInt({ min: 0n, max: 10_000_000n });
const stateArb = fc.constantFrom<DocumentState>("draft", "approved", "void", "discarded");
const actionArb = fc.constantFrom<DocumentAction>("approve", "void", "discard");
const kindArb = fc.constantFrom<SaleKind>("invoice", "credit_note", "debit_note");

function absBigInt(value: bigint): bigint {
  return value < 0n ? -value : value;
}

test("law: formatMinor and parseMinor round-trip across all minor places and reject excess precision", () => {
  fc.assert(
    fc.property(minorArb, placesArb, (minor, places) => {
      const formatted = formatMinor(minor, places);
      strictEqual(parseMinor(formatted, places), minor);
      strictEqual(parseMinor(`  ${formatted}  `, places), minor);
      if (minor > 0n) {
        strictEqual(parseMinor(`+${formatted}`, places), minor);
      }
      if (places > 0) {
        strictEqual(parseMinor(`${formatted}0`, places), undefined);
      } else {
        strictEqual(parseMinor(`${formatted}.1`, 0), undefined);
      }
    }),
    { seed: SEED, numRuns: 200 },
  );
  strictEqual(parseMinor("-0.00", 2), 0n);
  strictEqual(parseMinor("", 2), undefined);
  strictEqual(parseMinor("12.34.56", 2), undefined);
  strictEqual(parseMinor("1e2", 2), undefined);
});

test("law: isValidCurrency accepts only three uppercase ASCII letters and 0..=4 minor places", () => {
  fc.assert(
    fc.property(fc.string({ maxLength: 6 }), fc.integer({ min: -2, max: 8 }), (code, places) => {
      const want = /^[A-Z]{3}$/.test(code) && places >= 0 && places <= 4;
      strictEqual(isValidCurrency(code, places), want);
    }),
    { seed: SEED, numRuns: 200 },
  );
});

test("law: allocateMinor conserves total minor units, bounds per-line error, and preserves zero weights", () => {
  fc.assert(
    fc.property(
      fc.bigInt({ min: -1_000_000n, max: 1_000_000n }),
      fc.array(fc.bigInt({ min: 0n, max: 1000n }), { minLength: 1, maxLength: 10 }),
      (total, weights) => {
        const weightSum = weights.reduce((acc, w) => acc + w, 0n);
        const parts = allocateMinor(total, weights);
        if (weightSum === 0n) {
          strictEqual(parts, undefined);
          return;
        }
        ok(parts !== undefined);
        strictEqual(parts.length, weights.length);
        strictEqual(
          parts.reduce((acc, p) => acc + p, 0n),
          total,
        );
        for (let i = 0; i < weights.length; i += 1) {
          const part = parts[i];
          const weight = weights[i];
          ok(part !== undefined && weight !== undefined);
          if (weight === 0n) {
            strictEqual(part, 0n);
          }
          ok(absBigInt(part * weightSum - total * weight) < weightSum);
        }
        const negated = allocateMinor(-total, weights);
        deepStrictEqual(
          negated,
          parts.map((p) => -p),
        );
      },
    ),
    { seed: SEED, numRuns: 200 },
  );
  strictEqual(allocateMinor(100n, []), undefined);
  strictEqual(allocateMinor(100n, [1n, -1n]), undefined);
});

test("law: double-entry postingImbalance and negatePostingLines conserve balance and cancel on reversal", () => {
  fc.assert(
    fc.property(
      fc.array(minorArb, { minLength: 1, maxLength: 8 }),
      fc.bigInt({ min: 1n, max: 1_000_000n }),
      (prefix, delta) => {
        const sum = prefix.reduce((acc, x) => acc + x, 0n);
        const balanced = [...prefix, -sum].map((base) => ({ amount: base, base }));
        strictEqual(postingImbalance(balanced), 0n);

        const debits = balanced.filter((l) => l.base > 0n).reduce((a, l) => a + l.base, 0n);
        const credits = balanced.filter((l) => l.base < 0n).reduce((a, l) => a - l.base, 0n);
        strictEqual(debits, credits);

        const reversed = negatePostingLines(balanced);
        strictEqual(postingImbalance(reversed), 0n);
        for (let i = 0; i < balanced.length; i += 1) {
          const orig = balanced[i];
          const rev = reversed[i];
          ok(orig !== undefined && rev !== undefined);
          strictEqual(orig.base + rev.base, 0n);
        }

        const skewed = [...balanced, { amount: delta, base: delta }];
        strictEqual(postingImbalance(skewed), delta);
      },
    ),
    { seed: SEED, numRuns: 200 },
  );
  strictEqual(postingImbalance([]), undefined);
});

test("law: salesTotals conserves subtotal + taxTotal and yields balanced double-entry legs for every SaleKind", () => {
  fc.assert(
    fc.property(
      kindArb,
      fc.array(posMinorArb, { minLength: 1, maxLength: 6 }),
      fc.array(nonNegMinorArb, { minLength: 0, maxLength: 4 }),
      (kind, lines, taxes) => {
        const result = salesTotals(kind, lines, taxes);
        ok(result !== undefined);
        strictEqual(result.total, result.subtotal + result.taxTotal);
        const sign = saleSign(kind);
        strictEqual(result.receivable, sign * result.total);
        const legs = [
          { base: result.receivable },
          ...lines.map((a) => ({ base: -sign * a })),
          ...taxes.map((t) => ({ base: -sign * t })),
        ];
        strictEqual(postingImbalance(legs), 0n);
      },
    ),
    { seed: SEED, numRuns: 200 },
  );
  strictEqual(salesTotals("invoice", [], []), undefined);
  strictEqual(salesTotals("invoice", [0n], []), undefined);
  strictEqual(salesTotals("invoice", [100n], [-1n]), undefined);
});

test("law: transitionDocument enforces the exact document lifecycle with absorbing terminal states", () => {
  fc.assert(
    fc.property(stateArb, actionArb, actionArb, (state, a1, a2) => {
      strictEqual(canEditDocument(state), state === "draft");
      strictEqual(isTerminalDocument(state), state === "void" || state === "discarded");
      const next = transitionDocument(state, a1);
      if (isTerminalDocument(state)) {
        strictEqual(next, undefined);
      }
      if (next !== undefined) {
        ok(next !== "draft" && next !== state);
        const second = transitionDocument(next, a2);
        if (second !== undefined) {
          strictEqual(state, "draft");
          strictEqual(next, "approved");
          strictEqual(second, "void");
          ok(isTerminalDocument(second));
        }
      }
    }),
    { seed: SEED, numRuns: 200 },
  );
});

test("law: isValidDate and isValidPeriod enforce Gregorian calendar bounds and chronological ordering", () => {
  const validDateArb = fc
    .tuple(fc.integer({ min: 1, max: 9999 }), fc.integer({ min: 1, max: 12 }), fc.integer({ min: 1, max: 28 }))
    .map(([y, m, d]) => `${String(y).padStart(4, "0")}-${String(m).padStart(2, "0")}-${String(d).padStart(2, "0")}`);

  fc.assert(
    fc.property(validDateArb, validDateArb, (d1, d2) => {
      ok(isValidDate(d1));
      ok(isValidPeriod(null, null));
      ok(isValidPeriod(d1, null));
      ok(isValidPeriod(null, d2));
      strictEqual(isValidPeriod(d1, d2), d1 <= d2);
    }),
    { seed: SEED, numRuns: 200 },
  );
  ok(isValidDate("2024-02-29"));
  ok(isValidDate("2000-02-29"));
  strictEqual(isValidDate("1900-02-29"), false);
  strictEqual(isValidDate("2026-02-29"), false);
  strictEqual(isValidDate("2026-04-31"), false);
  strictEqual(isValidDate("0000-01-01"), false);
});
