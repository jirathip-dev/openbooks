export const MAX_MINOR_PLACES = 4;

const CURRENCY_CODE = /^[A-Z]{3}$/;
const DECIMAL_BODY = /^(\d+)(?:\.(\d+))?$/;

function isValidPlaces(places: number): boolean {
  return Number.isInteger(places) && places >= 0 && places <= MAX_MINOR_PLACES;
}

function absBigInt(value: bigint): bigint {
  return value < 0n ? -value : value;
}

export function isValidCurrency(code: string, places: number): boolean {
  return CURRENCY_CODE.test(code) && isValidPlaces(places);
}

export function formatMinor(minor: bigint, places: number): string {
  if (!isValidPlaces(places)) {
    throw new RangeError(`minor places must be an integer 0..=${MAX_MINOR_PLACES}`);
  }
  const sign = minor < 0n ? "-" : "";
  const abs = absBigInt(minor);
  if (places === 0) {
    return `${sign}${abs.toString()}`;
  }
  const scale = 10n ** BigInt(places);
  const whole = abs / scale;
  const frac = (abs % scale).toString().padStart(places, "0");
  return `${sign}${whole.toString()}.${frac}`;
}

export function parseMinor(input: string, places: number): bigint | undefined {
  if (!isValidPlaces(places)) {
    return undefined;
  }
  const trimmed = input.trim();
  if (trimmed.length === 0) {
    return undefined;
  }
  const negative = trimmed.startsWith("-");
  const body = negative || trimmed.startsWith("+") ? trimmed.slice(1) : trimmed;
  const match = DECIMAL_BODY.exec(body);
  if (!match) {
    return undefined;
  }
  const whole = match[1];
  const frac = match[2] ?? "";
  if (whole === undefined || frac.length > places) {
    return undefined;
  }
  const digits = `${whole}${frac.padEnd(places, "0")}`;
  const magnitude = BigInt(digits);
  return negative && magnitude !== 0n ? -magnitude : magnitude;
}

function compareRemainder(
  left: { readonly rem: bigint; readonly index: number },
  right: { readonly rem: bigint; readonly index: number },
): number {
  if (left.rem !== right.rem) {
    return left.rem > right.rem ? -1 : 1;
  }
  return left.index - right.index;
}

export function allocateMinor(total: bigint, weights: readonly bigint[]): bigint[] | undefined {
  let weightSum = 0n;
  for (const weight of weights) {
    if (weight < 0n) {
      return undefined;
    }
    weightSum += weight;
  }
  if (weightSum === 0n) {
    return undefined;
  }
  const parts: bigint[] = [];
  const ranked: { readonly rem: bigint; readonly index: number }[] = [];
  let sum = 0n;
  for (let index = 0; index < weights.length; index += 1) {
    const weight = weights[index];
    if (weight === undefined) {
      return undefined;
    }
    const exact = total * weight;
    const quotient = exact / weightSum;
    parts.push(quotient);
    sum += quotient;
    ranked.push({ rem: absBigInt(exact % weightSum), index });
  }
  const leftOver = total - sum;
  const count = Number(absBigInt(leftOver));
  const step = leftOver >= 0n ? 1n : -1n;
  ranked.sort(compareRemainder);
  for (let i = 0; i < count; i += 1) {
    const entry = ranked[i];
    if (entry === undefined) {
      break;
    }
    const current = parts[entry.index];
    if (current !== undefined) {
      parts[entry.index] = current + step;
    }
  }
  return parts;
}
