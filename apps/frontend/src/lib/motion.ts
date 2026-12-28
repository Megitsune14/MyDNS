export const REVEAL_MS = 600;
const WAVE_MS = 240;

export const EASE_OUT = [0.23, 1, 0.32, 1] as const;

export const ROLL_TIMING = { duration: REVEAL_MS, easing: `cubic-bezier(${EASE_OUT.join(", ")})` };

export const easeOut = (progress: number): number => 1 - (1 - progress) ** 5;
export const waveDelay = (position: number): number => WAVE_MS * (1 - (1 - position) ** 2);
