import { describe, expect, it } from "vitest";
import { groupLongPeriodByDay } from "@/components/charts/timeline";

const point = (day: number, hour: number) => ({
  hour: new Date(2026, 5, day, hour).toISOString(),
  total: 10,
  blocked: 1,
});

describe("groupLongPeriodByDay", () => {
  it("keeps the hours of a week", () => {
    const week = [point(1, 0), point(1, 5), point(8, 0)];
    expect(groupLongPeriodByDay(week)).toEqual(week);
  });

  it("adds up the hours of each local day over a longer period", () => {
    expect(groupLongPeriodByDay([point(1, 3), point(1, 23), point(20, 0)])).toEqual([
      { hour: point(1, 0).hour, total: 20, blocked: 2 },
      { hour: point(20, 0).hour, total: 10, blocked: 1 },
    ]);
  });
});
