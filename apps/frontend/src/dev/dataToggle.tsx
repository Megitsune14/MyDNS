import type { BlocklistSource } from "@mydns/shared";
import { createRoot } from "react-dom/client";
import { getToken, setToken } from "@/api/http";
import { BLOCKLIST_FIXTURES, type BlocklistFixture } from "./blocklistFixtures";

const SOURCES_PATH = "/api/v1/blocklists/sources";
const STATUS_PATH = "/api/v1/blocklists/status";

const isPatch = (body: unknown): body is Partial<BlocklistSource> =>
  typeof body === "object" && body !== null;

const stubBlocklists = ({ sources, status }: BlocklistFixture) => {
  const send = window.fetch.bind(window);
  let rows = sources;

  const edit = async (request: Request, id: string) => {
    if (request.method === "DELETE") rows = rows?.filter((row) => row._id !== id) ?? null;
    if (request.method === "PATCH") {
      const body: unknown = await request.json();
      if (isPatch(body)) {
        rows = rows?.map((row) => (row._id === id ? { ...row, ...body } : row)) ?? null;
      }
    }
    return Response.json({ ok: true });
  };

  window.fetch = async (input, init) => {
    const request = new Request(input, init);
    const { pathname } = new URL(request.url);
    if (pathname === STATUS_PATH) return Response.json(status);
    if (pathname.startsWith(`${SOURCES_PATH}/`)) {
      return edit(request, pathname.slice(SOURCES_PATH.length + 1));
    }
    if (pathname !== SOURCES_PATH || request.method !== "GET") return send(request);
    return rows
      ? Response.json(rows)
      : Response.json({ error: "Erreur interne du serveur" }, { status: 500 });
  };
};

const DataToggle = ({ active }: { active: string }) => (
  <nav
    aria-label="Test data"
    style={{
      position: "fixed",
      bottom: 12,
      left: "50%",
      translate: "-50%",
      zIndex: 100,
      display: "flex",
      padding: 2,
      borderRadius: 8,
      background: "#d4d4d4",
      font: "500 11px/20px system-ui, sans-serif",
      whiteSpace: "nowrap",
    }}
  >
    {Array.from(BLOCKLIST_FIXTURES, ([key, { label }]) => (
      <a
        key={key}
        href={`?data=${key}`}
        aria-current={key === active}
        style={{
          padding: "0 6px",
          borderRadius: 6,
          color: "#171717",
          background: key === active ? "#fff" : undefined,
        }}
      >
        {label}
      </a>
    ))}
  </nav>
);

export const startDataToggle = () => {
  if (window.location.pathname !== "/listes") return;
  const active = new URLSearchParams(window.location.search).get("data") ?? "";
  const fixture = BLOCKLIST_FIXTURES.get(active);
  if (!fixture) return;
  if (!getToken()) setToken("fixture");
  stubBlocklists(fixture);
  createRoot(document.body.appendChild(document.createElement("div"))).render(
    <DataToggle active={active} />,
  );
};
