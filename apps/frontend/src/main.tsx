import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./index.css";
import App from "./App";
import { router } from "@/router";

const container = document.getElementById("root");
if (!container) throw new Error("Missing #root element");

const render = () => {
  createRoot(container).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
};

if (import.meta.env.DEV) {
  const { startDataToggle } = await import("@/dev/dataToggle");
  startDataToggle();
}

void router.load().then(render);

const EVENT_FONTS = [
  '28px "Megitsune Burst"',
  '500 16px "Chakra Petch"',
  '700 16px "Chakra Petch"',
];

const loadEventFonts = () => {
  for (const font of EVENT_FONTS) void document.fonts.load(font).catch(() => {});
};

window.addEventListener("load", loadEventFonts, { once: true });
