import { MutationObserver } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { useNoticeStore } from "@/stores/notice";
import { loginMutation } from "./auth";
import { createQueryClient } from "./client";
import { deviceQuery, devicesQuery, updateDeviceMutation } from "./devices";
import { getToken } from "./http";
import { purgeQueryLogMutation, queryLogQuery } from "./queryLog";
import { deleteRuleMutation } from "./rules";

const respond = (status: number, body: unknown) => {
  vi.stubGlobal("fetch", () => Promise.resolve(new Response(JSON.stringify(body), { status })));
};

let client = createQueryClient();

beforeEach(() => {
  client = createQueryClient();
  useNoticeStore.getState().clear();
});
afterEach(() => {
  client.clear();
  vi.unstubAllGlobals();
  localStorage.clear();
});

test("renaming a device refreshes both the list and its own page", async () => {
  respond(200, []);
  await client.query(devicesQuery);
  await client.query(deviceQuery("1"));
  await new MutationObserver(client, updateDeviceMutation).mutate({ id: "1", alias: "Portable" });
  expect(client.getQueryState(devicesQuery.queryKey)?.isInvalidated).toBe(true);
  expect(client.getQueryState(deviceQuery("1").queryKey)?.isInvalidated).toBe(true);
});

test("purging the log refreshes every page already visited", async () => {
  respond(200, { items: [] });
  const pages = [1, 2].map((page) =>
    queryLogQuery({
      page,
      domain: "",
      action: "",
      clientIp: "",
      order: { sort: "timestamp", direction: "desc" },
    }),
  );
  for (const page of pages) await client.query(page);
  await new MutationObserver(client, purgeQueryLogMutation).mutate();
  expect(pages.map((page) => client.getQueryState(page.queryKey)?.isInvalidated)).toEqual([
    true,
    true,
  ]);
});

test("a login stores the token", async () => {
  respond(200, { token: "fresh" });
  await new MutationObserver(client, loginMutation).mutate({ username: "admin", password: "ok" });
  expect(getToken()).toBe("fresh");
});

test("a failed action is reported in the notice, a refused login is not", async () => {
  respond(401, { error: "Identifiants incorrects" });
  const credentials = { username: "admin", password: "wrong" };
  await expect(new MutationObserver(client, loginMutation).mutate(credentials)).rejects.toThrow(
    "Identifiants incorrects",
  );
  expect(useNoticeStore.getState().error).toBeNull();

  respond(500, { error: "Base indisponible" });
  await expect(new MutationObserver(client, deleteRuleMutation).mutate("1")).rejects.toThrow(
    "Base indisponible",
  );
  expect(useNoticeStore.getState().error).toBe("Base indisponible");
});
