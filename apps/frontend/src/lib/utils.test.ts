import { expect, test } from "vitest";
import { formatCount, splitSourceUrl } from "./utils";

test.each([
  [0, "0 entrée"],
  [1, "1 entrée"],
  [2, "2 entrées"],
  [1_000_000, "1\u202f000\u202f000 entrées"],
])("%d entries read %j", (count, text) => {
  expect(formatCount(count, "entrée", "entrées")).toBe(text);
});

test.each([
  ["https://a.test/lists/ads.txt", "https://a.test/lists/", "ads.txt"],
  ["https://a.test", "https://a.test/", ""],
  ["https://user:secret@a.test:8443/raw?private_token=secret", "https://a.test:8443/", "raw?…"],
])("%s is shown without its secrets", (url, folder, file) => {
  expect(splitSourceUrl(url)).toEqual({ folder, file });
});
