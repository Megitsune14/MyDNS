import { useEffect, useRef, type ReactNode } from "react";
import { startSky } from "@/lib/starrySky";

export const StarrySky = ({ children }: { children: ReactNode }) => {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    const content = contentRef.current;
    return canvas && content ? startSky(canvas, content) : undefined;
  }, []);

  return (
    <div ref={contentRef} className="relative isolate">
      <canvas
        ref={canvasRef}
        className="pointer-events-none fixed inset-0 -z-10 h-screen w-screen"
        aria-hidden
      />
      {children}
    </div>
  );
};
