interface Star {
  x: number;
  y: number;
  radius: number;
  alpha: number;
  speed: number;
  tint: number;
  twinkle: number;
  phase: number;
  depth: number;
  halo: number;
  near: boolean;
}

interface QuietZone {
  x: number;
  y: number;
  width: number;
  height: number;
}

const STAR_COUNT = 1100;
const NEAR_COUNT = 24;
const CLUSTER_COUNT = 26;
const SEED = 2027;
const MARGIN = 60;
const FULL_SCREEN_AREA = 1_166_400;
const HALO_SIZE = 128;
const MAX_FRAME_S = 0.05;
const ZONE_REFRESH_S = 0.25;
const TINTS = [0, 0, 1, 1, 1, 2];
const TINT_TOKENS = ["--star-orchid", "--star-violet", "--star-bright"];

const createRandom = (seed: number) => {
  let state = seed;
  return () => {
    state = (state * 16807) % 2147483647;
    return state / 2147483647;
  };
};

const createStars = (): Star[] => {
  const random = createRandom(SEED);
  const bell = () => (random() + random() + random() + random() - 2) / 2;
  const tint = () => TINTS[Math.floor(random() * TINTS.length)];
  const clusters = Array.from({ length: CLUSTER_COUNT }, () => ({
    x: random(),
    y: random(),
    spread: 0.03 + random() * 0.08,
  }));

  const far = Array.from({ length: STAR_COUNT }, (): Star => {
    let x = random();
    let y = random();
    if (random() < 0.38) {
      const cluster = clusters[Math.floor(random() * clusters.length)];
      x = cluster.x + bell() * cluster.spread;
      y = cluster.y + bell() * cluster.spread * 1.8;
    }
    const size = random() ** 5;
    return {
      x,
      y,
      radius: 0.72 + size * 1.05,
      alpha: 0.55 + 0.35 * random() + 0.1 * size,
      speed: 3 + size * 4,
      tint: tint(),
      twinkle: 0.4 + random() * 1.8,
      phase: random() * Math.PI * 2,
      depth: random() < 0.3 ? 0.75 : 0.25,
      halo: size > 0.12 ? 4 + size * 7 : 0,
      near: false,
    };
  });

  const placed: { x: number; y: number }[] = [];
  const distanceToPlaced = (x: number, y: number) =>
    Math.min(
      ...placed.map((other) => {
        const across = Math.abs(other.x - x);
        const dx = Math.min(across, 1 - across) * 1.8;
        return dx * dx + (other.y - y) ** 2;
      }),
    );

  const near = Array.from({ length: NEAR_COUNT }, (): Star[] => {
    let best = { x: random(), y: random() };
    let farthest = distanceToPlaced(best.x, best.y);
    for (let attempt = 1; attempt < 8; attempt++) {
      const candidate = { x: random(), y: random() };
      const distance = distanceToPlaced(candidate.x, candidate.y);
      if (distance > farthest) {
        farthest = distance;
        best = candidate;
      }
    }
    placed.push(best);
    const size = random() ** 1.6;
    const speed = 5.5 + size * 3;
    const companions = Array.from({ length: Math.floor(random() * 4) }, (): Star => ({
      x: best.x + bell() * 0.028,
      y: best.y + bell() * 0.05,
      radius: 0.7 + random() * 0.7,
      alpha: 0.9,
      speed,
      tint: tint(),
      twinkle: 0.5 + random(),
      phase: random() * Math.PI * 2,
      depth: 0.4,
      halo: 7,
      near: true,
    }));
    return [
      {
        ...best,
        radius: 1.45 + size * 0.95,
        alpha: 1,
        speed,
        tint: tint(),
        twinkle: 0.4 + random() * 1.4,
        phase: random() * Math.PI * 2,
        depth: 0.4,
        halo: 14 + size * 14,
        near: true,
      },
      ...companions,
    ];
  });

  return [...far, ...near.flat()];
};

const createHalo = (color: string) => {
  const halo = document.createElement("canvas");
  halo.width = HALO_SIZE;
  halo.height = HALO_SIZE;
  const context = halo.getContext("2d");
  if (!context) return halo;
  const middle = HALO_SIZE / 2;
  const gradient = context.createRadialGradient(middle, middle, 0, middle, middle, middle);
  for (const [stop, alpha] of [
    [0, 0.9],
    [0.2, 0.42],
    [0.5, 0.1],
    [1, 0],
  ]) {
    gradient.addColorStop(stop, `rgb(from ${color} r g b / ${alpha})`);
  }
  context.fillStyle = gradient;
  context.fillRect(0, 0, HALO_SIZE, HALO_SIZE);
  return halo;
};

const wrap = (value: number, size: number) => ((value % size) + size) % size;

export const startSky = (canvas: HTMLCanvasElement, content: HTMLElement): (() => void) => {
  const context = canvas.getContext("2d");
  if (!context) return () => {};

  const calm = window.matchMedia("(prefers-reduced-motion: reduce)");
  const stars = createStars();
  let tints: string[] = [];
  let halo = document.createElement("canvas");
  let haloStrength = 1;
  let zones: QuietZone[] = [];
  let zonesReadAt = -Infinity;
  let time = 0;
  let lastFrame = 0;
  let frame = 0;

  const readTheme = () => {
    const style = getComputedStyle(canvas);
    tints = TINT_TOKENS.map((token) => style.getPropertyValue(token).trim());
    halo = createHalo(style.getPropertyValue("--star-glow").trim());
    haloStrength = document.documentElement.dataset.theme === "light" ? 0.55 : 1;
  };

  const readZones = () => {
    zones = Array.from(content.querySelectorAll("[data-sky-quiet]"), (element) => {
      const box = element.getBoundingClientRect();
      return {
        x: box.left + box.width / 2,
        y: box.top + box.height / 2,
        width: box.width / 2 + 36,
        height: box.height / 2 + 28,
      };
    });
    zonesReadAt = time;
  };

  const visibility = (x: number, y: number, near: boolean) => {
    let visible = 1;
    for (const zone of zones) {
      const distance = ((x - zone.x) / zone.width) ** 6 + ((y - zone.y) / zone.height) ** 6;
      visible *= 1 - Math.exp(-distance) * (near ? 0.92 : 0.6);
    }
    return visible;
  };

  const draw = () => {
    const { clientWidth: width, clientHeight: height } = canvas;
    if (!width || !height) return;
    const density = Math.min(2, window.devicePixelRatio || 1);
    const pixelWidth = Math.round(width * density);
    const pixelHeight = Math.round(height * density);
    if (canvas.width !== pixelWidth || canvas.height !== pixelHeight) {
      canvas.width = pixelWidth;
      canvas.height = pixelHeight;
    }
    if (time - zonesReadAt > ZONE_REFRESH_S) readZones();

    context.setTransform(density, 0, 0, density, 0, 0);
    context.globalAlpha = 1;
    context.clearRect(0, 0, width, height);
    const farShown = STAR_COUNT * Math.min(1, (width * height) / FULL_SCREEN_AREA + 0.12);
    for (const [index, star] of stars.entries()) {
      if (!star.near && index > farShown) continue;
      const x = wrap(star.x * (width + 2 * MARGIN) - time * star.speed, width + 2 * MARGIN);
      const y = wrap(
        star.y * (height + 2 * MARGIN) + time * star.speed * 0.12,
        height + 2 * MARGIN,
      );
      const left = x - MARGIN;
      const top = y - MARGIN;
      const twinkle = 1 - star.depth * (0.5 + 0.5 * Math.sin(time * star.twinkle + star.phase));
      const alpha = star.alpha * twinkle * visibility(left, top, star.near);
      if (star.halo) {
        const size = star.halo * (0.85 + 0.15 * twinkle);
        context.globalAlpha = alpha * (star.near ? 0.8 : 0.6) * haloStrength;
        context.drawImage(halo, left - size, top - size, size * 2, size * 2);
      }
      context.globalAlpha = alpha;
      context.fillStyle = tints[star.tint];
      context.beginPath();
      context.arc(left, top, star.radius, 0, Math.PI * 2);
      context.fill();
    }
  };

  const animate = (now: number) => {
    if (lastFrame) time += Math.min(MAX_FRAME_S, (now - lastFrame) / 1000);
    lastFrame = now;
    draw();
    frame = requestAnimationFrame(animate);
  };

  const drawStill = () => {
    if (!calm.matches) return;
    readZones();
    draw();
  };

  const start = () => {
    cancelAnimationFrame(frame);
    lastFrame = 0;
    if (calm.matches) drawStill();
    else frame = requestAnimationFrame(animate);
  };

  const themeObserver = new MutationObserver(() => {
    readTheme();
    drawStill();
  });
  themeObserver.observe(document.documentElement, { attributeFilter: ["data-theme"] });
  const sizeObserver = new ResizeObserver(drawStill);
  sizeObserver.observe(canvas);
  sizeObserver.observe(content);
  calm.addEventListener("change", start);
  window.addEventListener("scroll", drawStill, { passive: true });

  readTheme();
  start();

  return () => {
    cancelAnimationFrame(frame);
    themeObserver.disconnect();
    sizeObserver.disconnect();
    calm.removeEventListener("change", start);
    window.removeEventListener("scroll", drawStill);
  };
};
