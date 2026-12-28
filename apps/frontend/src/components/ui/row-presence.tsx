import type { ReactNode } from "react";
import { AnimatePresence, MotionConfig, motion } from "motion/react";
import { EASE_OUT } from "@/lib/motion";

const COLLAPSE = { duration: 0.2, ease: EASE_OUT } as const;
const COLLAPSED = { height: 0, opacity: 0 };
const EXPANDED = { height: "auto", opacity: 1 };
const LEAVING = { ...COLLAPSED, pointerEvents: "none" } as const;

export const Rows = ({ className, children }: { className: string; children: ReactNode }) => (
  <MotionConfig reducedMotion="user" transition={COLLAPSE}>
    <div className={className}>
      <AnimatePresence initial={false}>{children}</AnimatePresence>
    </div>
  </MotionConfig>
);

export const Row = ({ className, children }: { className: string; children: ReactNode }) => (
  <motion.div
    className="-mx-1 overflow-hidden px-1"
    initial={COLLAPSED}
    animate={EXPANDED}
    exit={LEAVING}
  >
    <div className={className}>{children}</div>
  </motion.div>
);
