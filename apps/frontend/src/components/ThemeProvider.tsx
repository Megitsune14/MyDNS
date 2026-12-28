import { flushSync } from "react-dom";
import { createContext, useContext, useEffect, useState, type ReactNode } from "react";

type Theme = "dark" | "light";

interface ThemeContextValue {
  theme: Theme;
  toggle: (source: Element) => void;
}

const ThemeContext = createContext<ThemeContextValue | null>(null);

const revealFrom = (source: Element) => {
  const box = source.getBoundingClientRect();
  const x = box.left + box.width / 2;
  const y = box.top + box.height / 2;
  const radius = Math.hypot(
    Math.max(x, window.innerWidth - x),
    Math.max(y, window.innerHeight - y),
  );
  const { style } = document.documentElement;
  style.setProperty("--reveal-x", `${x}px`);
  style.setProperty("--reveal-y", `${y}px`);
  style.setProperty("--reveal-radius", `${radius}px`);
};

export const ThemeProvider = ({ children }: { children: ReactNode }) => {
  const [theme, setTheme] = useState<Theme>(() =>
    document.documentElement.dataset.theme === "light" ? "light" : "dark",
  );

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    localStorage.setItem("mydns_theme", theme);
    const background = getComputedStyle(document.documentElement).getPropertyValue("--bg-primary");
    document.querySelector('meta[name="theme-color"]')?.setAttribute("content", background.trim());
  }, [theme]);

  return (
    <ThemeContext.Provider
      value={{
        theme,
        toggle: (source) => {
          revealFrom(source);
          const flip = () => flushSync(() => setTheme((t) => (t === "dark" ? "light" : "dark")));
          if ("startViewTransition" in document) document.startViewTransition(flip);
          else flip();
        },
      }}
    >
      {children}
    </ThemeContext.Provider>
  );
};

export const useTheme = () => {
  const ctx = useContext(ThemeContext);
  if (!ctx) throw new Error("useTheme must be used within ThemeProvider");
  return ctx;
};
