// FEAT-RESULT-VIZ-001 — lays `metrics.monthlyReturns` out as one row per year.

export interface MonthlyGridRow {
  year: string;
  /** January to December; null where the run has no bar in that month. */
  months: (number | null)[];
  /** The months compounded, so it is the year's return over the bars tested. */
  total: number;
}

export function monthlyGrid(monthlyReturns: Readonly<Record<string, number>>): MonthlyGridRow[] {
  const rows = new Map<string, MonthlyGridRow>();
  for (const key of Object.keys(monthlyReturns).sort()) {
    const match = /^(\d{4})-(0[1-9]|1[0-2])$/.exec(key);
    if (!match) throw new RangeError(`not a YYYY-MM month: ${key}`);
    const [, year, month] = match;
    const row = rows.get(year) ?? { year, months: new Array<number | null>(12).fill(null), total: 0 };
    row.months[Number(month) - 1] = monthlyReturns[key];
    row.total = (1 + row.total) * (1 + monthlyReturns[key]) - 1;
    rows.set(year, row);
  }
  return [...rows.values()];
}
