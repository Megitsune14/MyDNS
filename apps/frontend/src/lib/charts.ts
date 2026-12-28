import { createElement, lazy, useState, type ComponentType, type ReactNode } from "react";

const Render = ({ render }: { render: () => ReactNode }) => render();

const lazyNamed = <K extends string, P extends object>(
  importModule: () => Promise<Record<K, ComponentType<P>>>,
  name: K,
) => {
  let loaded: ComponentType<P> | undefined;
  const load = async () => {
    loaded = (await importModule())[name];
  };
  const AfterLoad = lazy(async () => {
    await load();
    return { default: Render };
  });
  const Loadable = (props: P) => {
    "use no memo";

    const [Ready] = useState(() => loaded);
    if (Ready) return createElement(Ready, props);
    return createElement(AfterLoad, {
      render: () => loaded && createElement(loaded, props),
    });
  };
  return Object.assign(Loadable, { load });
};

export const ActivityChart = lazyNamed(
  () => import("@/components/dashboard/ActivityChart"),
  "ActivityChart",
);
export const TrafficChart = lazyNamed(
  () => import("@/components/stats/TrafficChart"),
  "TrafficChart",
);

export const prefetchChart = (chart: { load: () => Promise<unknown> }): void => {
  void chart.load().catch(() => {});
};
