// Types for slabMotion.js (plain JavaScript so docs/site/build.mjs can write it into the guide pages).

/** How the Slab is colored where it plays: attributes for each part. */
export type SlabLook = {
  dim: Record<string, string>;
  lit: Record<string, string>;
  cut: Record<string, string>;
  /** One screen pixel in viewBox units. */
  px: number;
  /** Peak marks beside the Slab (the svg needs room for them). */
  peaks?: boolean;
};
export type SlabMotion = "together" | "playhead" | "meter" | "speaker";

export const SLAB: string;
export const TURNS: SlabMotion[];
export function wave(phase: number): number[];
export function peaks(lv: number[]): number[];
export function playSlab(svg: SVGSVGElement, name: SlabMotion, look: SlabLook): Animation[];
export function stillMeter(svg: SVGSVGElement, look: SlabLook): void;
