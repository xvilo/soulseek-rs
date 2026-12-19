import { useEffect, useState } from "react";
import type { Settings } from "./api/types";
import type { SeekSocket } from "./api/socket";

/** What seekd's `/api/appearance` answers: the theme resolved by the same
 * code the apps use, with contrast and accent already applied. */
export interface Appearance {
  themes: { id: string; name: string }[];
  theme: string;
  colors: Record<ColorToken, string>;
  radius: number;
  unit: number;
  row_height: number;
  gap: number;
  font_scale: number;
  reduce_motion: boolean;
  font: "bundled" | "system" | { custom: string };
}

export type ColorToken =
  | "background"
  | "chrome"
  | "surface"
  | "surface_hover"
  | "border"
  | "text"
  | "text_muted"
  | "accent"
  | "accent_text"
  | "upload"
  | "success"
  | "warning"
  | "danger"
  | "selection";

const BASE_TEXT = { small: 12, body: 14, large: 16, title: 20 };
const SYSTEM_FONTS = 'system-ui, -apple-system, "Segoe UI", sans-serif';

export function applyAppearance(appearance: Appearance, root: HTMLElement = document.documentElement) {
  for (const [token, value] of Object.entries(appearance.colors)) {
    root.style.setProperty(`--${token.replace("_", "-")}`, value);
  }
  root.style.setProperty("--radius", `${appearance.radius}px`);
  root.style.setProperty("--unit", `${appearance.unit}px`);
  root.style.setProperty("--row-height", `${appearance.row_height * appearance.font_scale}px`);
  root.style.setProperty("--gap", `${appearance.gap}px`);
  for (const [size, px] of Object.entries(BASE_TEXT)) {
    root.style.setProperty(`--text-${size}`, `${px * appearance.font_scale}px`);
  }
  const font = appearance.font;
  const family =
    font === "bundled"
      ? `"IBM Plex Sans", ${SYSTEM_FONTS}`
      : font === "system"
        ? SYSTEM_FONTS
        : `"${font.custom.replace(/"/g, "")}", ${SYSTEM_FONTS}`;
  root.style.setProperty("--font", family);
  // Tables use the condensed cut so more columns fit, as in the desktop app.
  root.style.setProperty("--font-table", font === "bundled" ? `"IBM Plex Sans Condensed", ${family}` : family);
  root.classList.toggle("reduce-motion", appearance.reduce_motion);
  root.dataset.dark = String(luminance(appearance.colors.background) < 0.5);
}

/** Fetches the appearance again whenever the appearance settings change. */
export function useAppearance(socket: SeekSocket, settings: Settings | null): Appearance | null {
  const [appearance, setAppearance] = useState<Appearance | null>(null);
  const key = settings ? JSON.stringify(settings.appearance) : "";
  useEffect(() => {
    let current = true;
    void socket.appearance().then((next) => {
      if (!current || !next) return;
      applyAppearance(next);
      setAppearance(next);
    });
    return () => {
      current = false;
    };
  }, [socket, key]);
  return appearance;
}

function channel(value: number): number {
  return value <= 0.03928 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
}

function rgb(hex: string): [number, number, number] {
  const value = parseInt(hex.slice(1), 16);
  return [(value >> 16) & 255, (value >> 8) & 255, value & 255];
}

function luminance(hex: string): number {
  const [r, g, b] = rgb(hex).map((v) => channel(v / 255)) as [number, number, number];
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function contrast(a: string, b: string): number {
  const [light, dark] = [luminance(a), luminance(b)].sort((x, y) => y - x) as [number, number];
  return (light + 0.05) / (dark + 0.05);
}

function hslToHex(h: number, s: number, l: number): string {
  const k = (n: number) => (n + h * 12) % 12;
  const a = s * Math.min(l, 1 - l);
  const f = (n: number) => l - a * Math.max(-1, Math.min(k(n) - 3, Math.min(9 - k(n), 1)));
  return `#${[f(0), f(8), f(4)].map((v) => Math.round(v * 255).toString(16).padStart(2, "0")).join("")}`;
}

function mix(a: string, b: string, amount: number): string {
  const [x, y] = [rgb(a), rgb(b)];
  return `#${x.map((v, i) => Math.round(v + ((y[i] ?? 0) - v) * amount).toString(16).padStart(2, "0")).join("")}`;
}

/** FNV-1a, the same hue as the apps give the name. */
function nameHue(name: string): number {
  let hash = 0x811c9dc5;
  for (const byte of new TextEncoder().encode(name)) {
    hash ^= byte;
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return (hash % 360) / 360;
}

const nameColors = new Map<string, string>();

/** A tint per user that keeps AA contrast on every ground, as the desktop
 * app picks it. */
export function nameColor(name: string, colors: Appearance["colors"] | undefined): string | undefined {
  if (!colors) return undefined;
  const key = `${colors.background}${colors.chrome}${colors.surface}${colors.accent}|${name}`;
  const cached = nameColors.get(key);
  if (cached) return cached;
  const grounds = [
    colors.background,
    colors.chrome,
    colors.surface,
    colors.selection,
    mix(colors.chrome, colors.accent, 0.12),
  ];
  const dark = luminance(colors.background) < 0.5;
  let lightness = dark ? 0.7 : 0.4;
  const step = dark ? 0.02 : -0.02;
  let color = hslToHex(nameHue(name), 0.55, lightness);
  while (!grounds.every((ground) => contrast(color, ground) >= 4.5) && lightness >= 0.04 && lightness <= 0.96) {
    lightness += step;
    color = hslToHex(nameHue(name), 0.55, lightness);
  }
  nameColors.set(key, color);
  return color;
}
