import { useLayoutEffect, type RefObject } from "react";

export const useScrollTop = (ref: RefObject<HTMLElement | null>, key: string, stale: boolean) => {
  useLayoutEffect(() => {
    if (!stale) ref.current?.scrollTo(0, 0);
  }, [ref, key, stale]);
};
