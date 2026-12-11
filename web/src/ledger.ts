export type DocumentState = "draft" | "approved" | "void" | "discarded";
export type DocumentAction = "approve" | "void" | "discard";
export type SaleKind = "invoice" | "credit_note" | "debit_note";

export type PostingLeg = {
  readonly amount: bigint;
  readonly base: bigint;
};

export type SalesTotals = {
  readonly subtotal: bigint;
  readonly taxTotal: bigint;
  readonly total: bigint;
  readonly receivable: bigint;
};

const ISO_DATE = /^(\d{4})-(\d{2})-(\d{2})$/;

export function canEditDocument(state: DocumentState): boolean {
  return state === "draft";
}

export function isTerminalDocument(state: DocumentState): boolean {
  return state === "void" || state === "discarded";
}

export function transitionDocument(state: DocumentState, action: DocumentAction): DocumentState | undefined {
  if (state === "draft" && action === "approve") {
    return "approved";
  }
  if (state === "draft" && action === "discard") {
    return "discarded";
  }
  if (state === "approved" && action === "void") {
    return "void";
  }
  return undefined;
}

export function saleSign(kind: SaleKind): 1n | -1n {
  return kind === "credit_note" ? -1n : 1n;
}

export function postingImbalance(lines: readonly { readonly base: bigint }[]): bigint | undefined {
  if (lines.length === 0) {
    return undefined;
  }
  let sum = 0n;
  for (const line of lines) {
    sum += line.base;
  }
  return sum;
}

export function negatePostingLines<T extends PostingLeg>(lines: readonly T[]): T[] {
  return lines.map((line) => ({
    ...line,
    amount: -line.amount,
    base: -line.base,
  }));
}

export function salesTotals(
  kind: SaleKind,
  lineAmounts: readonly bigint[],
  taxAmounts: readonly bigint[],
): SalesTotals | undefined {
  if (lineAmounts.length === 0) {
    return undefined;
  }
  let subtotal = 0n;
  for (const amount of lineAmounts) {
    if (amount <= 0n) {
      return undefined;
    }
    subtotal += amount;
  }
  let taxTotal = 0n;
  for (const tax of taxAmounts) {
    if (tax < 0n) {
      return undefined;
    }
    taxTotal += tax;
  }
  const total = subtotal + taxTotal;
  return {
    subtotal,
    taxTotal,
    total,
    receivable: saleSign(kind) * total,
  };
}

function daysInMonth(year: number, month: number): number {
  if (month === 2) {
    const leap = year % 4 === 0 && (year % 100 !== 0 || year % 400 === 0);
    return leap ? 29 : 28;
  }
  if (month === 4 || month === 6 || month === 9 || month === 11) {
    return 30;
  }
  return 31;
}

export function isValidDate(text: string): boolean {
  const match = ISO_DATE.exec(text);
  if (!match) {
    return false;
  }
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  if (year < 1 || year > 9999 || month < 1 || month > 12) {
    return false;
  }
  return day >= 1 && day <= daysInMonth(year, month);
}

export function isValidPeriod(from: string | null, to: string | null): boolean {
  if (from !== null && !isValidDate(from)) {
    return false;
  }
  if (to !== null && !isValidDate(to)) {
    return false;
  }
  if (from !== null && to !== null) {
    return from <= to;
  }
  return true;
}
