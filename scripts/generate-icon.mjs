#!/usr/bin/env node
/**
 * Generates Vetra's master vector icons and multi-resolution Windows `.ico` files
 * (16, 24, 32, 48, 64 px 32-bpp ARGB DIB frames + 256 px PNG frame) with zero
 * external dependencies.
 *
 * Always writes both named variants:
 *   - `assets/icon-framed.{svg,ico}`    (original dark graphite squircle tile)
 *   - `assets/icon-frameless.{svg,ico}` (open-V 3D spiral silhouette without background)
 * and copies the active variant to `assets/icon.{svg,ico}`.
 *
 * Usage:
 *   node scripts\generate-icon.mjs              # defaults to --frameless
 *   node scripts\generate-icon.mjs --frameless  # activate frameless icon
 *   node scripts\generate-icon.mjs --framed     # activate original framed icon
 */

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import zlib from 'node:zlib';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT_DIR = path.resolve(__dirname, '..');
const ASSETS_DIR = path.join(ROOT_DIR, 'assets');
const SVG_PATH = path.join(ASSETS_DIR, 'icon.svg');
const ICO_PATH = path.join(ASSETS_DIR, 'icon.ico');
const FRAMED_SVG_PATH = path.join(ASSETS_DIR, 'icon-framed.svg');
const FRAMED_ICO_PATH = path.join(ASSETS_DIR, 'icon-framed.ico');
const FRAMELESS_SVG_PATH = path.join(ASSETS_DIR, 'icon-frameless.svg');
const FRAMELESS_ICO_PATH = path.join(ASSETS_DIR, 'icon-frameless.ico');

// ---------------------------------------------------------------------------
// Exact vector geometry (256x256 master grid)
// ---------------------------------------------------------------------------
const xL = (y) => +(48 + (78 * (y - 58)) / 150).toFixed(1);
const r1 = (v) => +v.toFixed(1);

// Top-left corner fillet setback (d = 7.2)
const D_TOP = 7.2;
const K_FILLET = 0.58;
const P1A = [r1(48 + 0.4619 * D_TOP), r1(58 + 0.8869 * D_TOP)];
const C1A = [r1(P1A[0] + K_FILLET * (48 - P1A[0])), r1(P1A[1] + K_FILLET * (58 - P1A[1]))];
const P1B = [r1(48 + 0.9667 * D_TOP), r1(58 - 0.2559 * D_TOP)];
const C1B = [r1(P1B[0] + K_FILLET * (48 - P1B[0])), r1(P1B[1] + K_FILLET * (58 - P1B[1]))];

const P2A = [r1(82 - 0.9667 * D_TOP), r1(49 + 0.2559 * D_TOP)];
const C2A = [r1(P2A[0] + K_FILLET * (82 - P2A[0])), r1(P2A[1] + K_FILLET * (49 - P2A[1]))];
const P2B = [r1(82 + 0.4116 * D_TOP), r1(49 + 0.9114 * D_TOP)];
const C2B = [r1(P2B[0] + K_FILLET * (82 - P2B[0])), r1(P2B[1] + K_FILLET * (49 - P2B[1]))];

function crestPaths() {
  const turn1D =
    `M ${P1A[0]} ${P1A[1]} ` +
    `C ${C1A[0]} ${C1A[1]}, ${C1B[0]} ${C1B[1]}, ${P1B[0]} ${P1B[1]} ` +
    `L ${P2A[0]} ${P2A[1]} ` +
    `C ${C2A[0]} ${C2A[1]}, ${C2B[0]} ${C2B[1]}, ${P2B[0]} ${P2B[1]} ` +
    `C 96 80, 110 96, 128 97 ` +
    `C 152 98, 184 76, 216 50 ` +
    `C 202 86, 174 116, 138 123 ` +
    `C 110 128, 88 120, ${xL(106)} 106 Z`;

  const turn2D =
    `M ${xL(124)} 124 ` +
    `C 106 140, 152 136, 194 108 ` +
    `C 180 138, 154 157, 126 160 ` +
    `C 108 162, 95 154, ${xL(144)} 144 Z`;

  const turn3D =
    `M ${xL(162)} 162 ` +
    `C 118 174, 146 171, 168 154 ` +
    `C 158 171, 149 184, 142 192 ` +
    `C 134 201, 121 201, ${xL(185)} 185 Z`;

  return { turn1D, turn2D, turn3D };
}

function generateFramedSvg() {
  const { turn1D, turn2D, turn3D } = crestPaths();
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="256" height="256">
  <defs>
    <linearGradient id="tile-bg" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="#212636"/>
      <stop offset="50%" stop-color="#151821"/>
      <stop offset="100%" stop-color="#0d0f15"/>
    </linearGradient>
    <radialGradient id="tile-glow" cx="50%" cy="19%" r="66%">
      <stop offset="0%" stop-color="#4e64a3" stop-opacity="0.28"/>
      <stop offset="100%" stop-color="#14161c" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="tile-border" x1="0%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="#3d4766"/>
      <stop offset="100%" stop-color="#1f2433"/>
    </linearGradient>
    <linearGradient id="vortex-rim" x1="0%" y1="0%" x2="100%" y2="0%">
      <stop offset="0%" stop-color="#1b2440"/>
      <stop offset="50%" stop-color="#2a3761"/>
      <stop offset="100%" stop-color="#1b2440"/>
    </linearGradient>
    <linearGradient id="vortex-turn-1" x1="0%" y1="20%" x2="100%" y2="5%">
      <stop offset="0%" stop-color="#5875c4"/>
      <stop offset="45%" stop-color="#86a9fa"/>
      <stop offset="82%" stop-color="#d4e5ff"/>
      <stop offset="100%" stop-color="#f6f9ff"/>
    </linearGradient>
    <linearGradient id="vortex-turn-2" x1="0%" y1="30%" x2="100%" y2="10%">
      <stop offset="0%" stop-color="#4f6ab8"/>
      <stop offset="48%" stop-color="#88abfc"/>
      <stop offset="100%" stop-color="#f0f6ff"/>
    </linearGradient>
    <linearGradient id="vortex-turn-3" x1="0%" y1="30%" x2="100%" y2="20%">
      <stop offset="0%" stop-color="#4862ad"/>
      <stop offset="52%" stop-color="#84a8fa"/>
      <stop offset="100%" stop-color="#eaf2ff"/>
    </linearGradient>
  </defs>

  <!-- Rounded graphite tile -->
  <rect x="12" y="12" width="232" height="232" rx="54" fill="url(#tile-bg)"/>
  <rect x="12" y="12" width="232" height="232" rx="54" fill="url(#tile-glow)"/>
  <rect x="13.5" y="13.5" width="229" height="229" rx="52.5" fill="none" stroke="url(#tile-border)" stroke-width="3"/>

  <!-- Receding 3D vortex funnel turns -->
  <path d="M 60 56 C 103 40, 158 40, 204 52 C 196 59, 186 61, 176 59 C 146 50, 110 50, 80 60 C 72 62, 65 60, 60 56 Z" fill="url(#vortex-rim)" fill-opacity="0.80"/>
  <path d="M 192 74 C 158 86, 114 100, 82 118 L 92 135 C 122 116, 156 102, 182 90 Z" fill="#212e54" fill-opacity="0.82"/>
  <path d="M 174 122 C 146 132, 116 144, 98 158 L 107 172 C 126 158, 148 147, 166 138 Z" fill="#1d2747" fill-opacity="0.82"/>

  <!-- Foreground 3-turn V whirlwind crests -->
  <path d="${turn3D}" fill="url(#vortex-turn-3)"/>
  <path d="${turn2D}" fill="url(#vortex-turn-2)"/>
  <path d="${turn1D}" fill="url(#vortex-turn-1)"/>
</svg>
`;
}

const FRAMELESS_SCALE = 1.36;
const FRAMELESS_CX = 133.1;
const FRAMELESS_CY = 123.8;

function framelessCrestPaths() {
  const turn1D =
    'M 51.5 64.8 ' +
    'C 46.7 55.5, 50.2 51.5, 58.5 51.5 ' +
    'C 73.5 51.5, 85.5 56.7, 90.2 67.2 ' +
    'C 99.2 87.1, 110 96, 128 97 ' +
    'C 152 98, 184 76, 216 50 ' +
    'C 202 86, 174 116, 138 123 ' +
    'C 120.6 126.1, 105.6 124.2, 93.1 119 ' +
    'C 82.9 114.7, 71.1 102.5, 65.2 91 Z';
  const turn2D =
    `M ${xL(124)} 124 ` +
    `C 106 140, 148 134, 185 109.5 ` +
    `C 170.5 136.5, 149 156, 126 160 ` +
    `C 108 162, 95 154, ${xL(144)} 144 Z`;

  const turn3D =
    `M ${xL(162)} 162 ` +
    `C 118 174, 142 170, 161.5 155 ` +
    `C 153 171, 147 183, 142 192 ` +
    `C 134 201, 121 201, ${xL(185)} 185 Z`;

  return { turn1D, turn2D, turn3D };
}

function generateFramelessSvg() {
  const { turn1D, turn2D, turn3D } = framelessCrestPaths();
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="256" height="256">
  <defs>
    <linearGradient id="vortex-back-1" x1="0%" y1="100%" x2="100%" y2="0%">
      <stop offset="0%" stop-color="#2a4ba6"/>
      <stop offset="100%" stop-color="#4571e3"/>
    </linearGradient>
    <linearGradient id="vortex-back-2" x1="0%" y1="100%" x2="100%" y2="0%">
      <stop offset="0%" stop-color="#244194"/>
      <stop offset="100%" stop-color="#3d65cf"/>
    </linearGradient>
    <linearGradient id="vortex-turn-1" x1="0%" y1="20%" x2="100%" y2="5%">
      <stop offset="0%" stop-color="#4472e6"/>
      <stop offset="45%" stop-color="#689cff"/>
      <stop offset="82%" stop-color="#87b8ff"/>
      <stop offset="100%" stop-color="#9ec8ff"/>
    </linearGradient>
    <linearGradient id="vortex-turn-2" x1="0%" y1="30%" x2="100%" y2="10%">
      <stop offset="0%" stop-color="#3c67d6"/>
      <stop offset="48%" stop-color="#6295fc"/>
      <stop offset="100%" stop-color="#95c1ff"/>
    </linearGradient>
    <linearGradient id="vortex-turn-3" x1="0%" y1="30%" x2="100%" y2="20%">
      <stop offset="0%" stop-color="#355cc7"/>
      <stop offset="50%" stop-color="#5a8df7"/>
      <stop offset="100%" stop-color="#8cb9ff"/>
    </linearGradient>
  </defs>

  <!-- Open-V 3D spiral ribbon silhouette (+36% larger, dual-theme balanced contrast) -->
  <g transform="translate(128 128) scale(${FRAMELESS_SCALE}) translate(-${FRAMELESS_CX} -${FRAMELESS_CY})">
    <path d="M 192 74 C 158 86, 114 100, 82 118 L 92 135 C 122 116, 156 102, 182 90 Z" fill="url(#vortex-back-1)" fill-opacity="0.96"/>
    <path d="M 166 123 C 142 133, 116 144, 98 158 L 107 172 C 126 158, 143 147, 158 139 Z" fill="url(#vortex-back-2)" fill-opacity="0.96"/>
    <path d="${turn3D}" fill="url(#vortex-turn-3)"/>
    <path d="${turn2D}" fill="url(#vortex-turn-2)"/>
    <path d="${turn1D}" fill="url(#vortex-turn-1)"/>
  </g>
</svg>
`;
}

// ---------------------------------------------------------------------------
// Analytical SDF / supersampled vector rasterizer
// ---------------------------------------------------------------------------
const clamp = (v, lo = 0, hi = 1) => (v < lo ? lo : v > hi ? hi : v);
const lerp = (a, b, t) => a + (b - a) * t;
const mixColor = (c1, c2, t) => [lerp(c1[0], c2[0], t), lerp(c1[1], c2[1], t), lerp(c1[2], c2[2], t)];
const blendOver = (dst, src, a) => {
  const ca = clamp(a);
  return [dst[0] * (1 - ca) + src[0] * ca, dst[1] * (1 - ca) + src[1] * ca, dst[2] * (1 - ca) + src[2] * ca];
};
const compositeOver = (dstRGBA, srcRGB, srcA) => {
  const sa = clamp(srcA);
  if (sa <= 0) return dstRGBA;
  const da = dstRGBA[3];
  const outA = sa + da * (1 - sa);
  if (outA <= 1e-6) return [0, 0, 0, 0];
  return [
    (srcRGB[0] * sa + dstRGBA[0] * da * (1 - sa)) / outA,
    (srcRGB[1] * sa + dstRGBA[1] * da * (1 - sa)) / outA,
    (srcRGB[2] * sa + dstRGBA[2] * da * (1 - sa)) / outA,
    outA,
  ];
};
function hex(h) {
  const n = parseInt(h.slice(1), 16);
  return [((n >> 16) & 255) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255];
}
function evalStops(stops, t) {
  const tc = clamp(t);
  for (let i = 0; i < stops.length - 1; i++) {
    if (tc <= stops[i + 1][0]) {
      return mixColor(stops[i][1], stops[i + 1][1], (tc - stops[i][0]) / Math.max(1e-6, stops[i + 1][0] - stops[i][0]));
    }
  }
  return stops[stops.length - 1][1];
}
function linGrad(px, py, bbox, x1p, y1p, x2p, y2p, stops) {
  const x1 = bbox[0] + (bbox[2] - bbox[0]) * x1p;
  const y1 = bbox[1] + (bbox[3] - bbox[1]) * y1p;
  const x2 = bbox[0] + (bbox[2] - bbox[0]) * x2p;
  const y2 = bbox[1] + (bbox[3] - bbox[1]) * y2p;
  const dx = x2 - x1;
  const dy = y2 - y1;
  return evalStops(stops, ((px - x1) * dx + (py - y1) * dy) / Math.max(1e-6, dx * dx + dy * dy));
}
function sdRoundBox(px, py, cx, cy, hx, hy, r) {
  const qx = Math.abs(px - cx) - hx + r;
  const qy = Math.abs(py - cy) - hy + r;
  return Math.hypot(Math.max(qx, 0), Math.max(qy, 0)) + Math.min(Math.max(qx, qy), 0) - r;
}
function polyBBox(poly) {
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  for (const [x, y] of poly) {
    if (x < x0) x0 = x;
    if (y < y0) y0 = y;
    if (x > x1) x1 = x;
    if (y > y1) y1 = y;
  }
  return [x0, y0, x1, y1];
}
function sdPolygon(px, py, poly, bb) {
  if (bb && (px < bb[0] - 18 || px > bb[2] + 18 || py < bb[1] - 18 || py > bb[3] + 18)) return 20;
  let d2 = Infinity;
  let s = 1;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    const xi = poly[i][0], yi = poly[i][1];
    const xj = poly[j][0], yj = poly[j][1];
    const ex = xj - xi, ey = yj - yi;
    const wx = px - xi, wy = py - yi;
    const t = clamp((wx * ex + wy * ey) / Math.max(1e-6, ex * ex + ey * ey));
    const bx = wx - ex * t, by = wy - ey * t;
    const dist2 = bx * bx + by * by;
    if (dist2 < d2) d2 = dist2;
    const c1 = py >= yi, c2 = py < yj, c3 = ex * wy > ey * wx;
    if ((c1 && c2 && c3) || (!c1 && !c2 && !c3)) s = -s;
  }
  return s * Math.sqrt(d2);
}
function sampleCubic(p0, p1, p2, p3, steps = 24) {
  const pts = [];
  for (let i = 1; i <= steps; i++) {
    const t = i / steps;
    const mt = 1 - t;
    pts.push([
      mt * mt * mt * p0[0] + 3 * mt * mt * t * p1[0] + 3 * mt * t * t * p2[0] + t * t * t * p3[0],
      mt * mt * mt * p0[1] + 3 * mt * mt * t * p1[1] + 3 * mt * t * t * p2[1] + t * t * t * p3[1],
    ]);
  }
  return pts;
}
function evalBezierChain(segs) {
  const pts = [segs[0][0]];
  for (const [p0, p1, p2, p3, n] of segs) pts.push(...sampleCubic(p0, p1, p2, p3, n || 24));
  return pts;
}

const TILE_BB = [12, 12, 244, 244];
const TILE_BG_STOPS = [[0, hex('#212636')], [0.5, hex('#151821')], [1, hex('#0d0f15')]];
const TILE_BORDER_STOPS = [[0, hex('#3d4766')], [1, hex('#1f2433')]];

const POLY_RIM = evalBezierChain([
  [[60, 56], [103, 40], [158, 40], [204, 52], 24],
  [[204, 52], [196, 59], [186, 61], [176, 59], 8],
  [[176, 59], [146, 50], [110, 50], [80, 60], 22],
  [[80, 60], [72, 62], [65, 60], [60, 56], 8],
]);
const POLY_BACK1 = evalBezierChain([
  [[192, 74], [158, 86], [114, 100], [82, 118], 22],
  [[82, 118], [85, 124], [88, 130], [92, 135], 8],
  [[92, 135], [122, 116], [156, 102], [182, 90], 22],
  [[182, 90], [186, 85], [190, 80], [192, 74], 8],
]);
const POLY_BACK2 = evalBezierChain([
  [[174, 122], [146, 132], [116, 144], [98, 158], 20],
  [[98, 158], [101, 163], [104, 168], [107, 172], 8],
  [[107, 172], [126, 158], [148, 147], [166, 138], 20],
  [[166, 138], [170, 133], [172, 128], [174, 122], 8],
]);
const POLY_TURN1 = evalBezierChain([
  [P1A, C1A, C1B, P1B, 14],
  [P1B, [r1(lerp(P1B[0], P2A[0], 0.33)), r1(lerp(P1B[1], P2A[1], 0.33))], [r1(lerp(P1B[0], P2A[0], 0.67)), r1(lerp(P1B[1], P2A[1], 0.67))], P2A, 8],
  [P2A, C2A, C2B, P2B, 14],
  [P2B, [96, 80], [110, 96], [128, 97], 24],
  [[128, 97], [152, 98], [184, 76], [216, 50], 26],
  [[216, 50], [202, 86], [174, 116], [138, 123], 26],
  [[138, 123], [110, 128], [88, 120], [xL(106), 106], 20],
  [[xL(106), 106], [r1(lerp(xL(106), P1A[0], 0.33)), r1(lerp(106, P1A[1], 0.33))], [r1(lerp(xL(106), P1A[0], 0.67)), r1(lerp(106, P1A[1], 0.67))], P1A, 14],
]);
const POLY_TURN2 = evalBezierChain([
  [[xL(124), 124], [106, 140], [152, 136], [194, 108], 24],
  [[194, 108], [180, 138], [154, 157], [126, 160], 24],
  [[126, 160], [108, 162], [95, 154], [xL(144), 144], 18],
  [[xL(144), 144], [xL(137), 137], [xL(131), 131], [xL(124), 124], 8],
]);
const POLY_TURN3 = evalBezierChain([
  [[xL(162), 162], [118, 174], [146, 171], [168, 154], 20],
  [[168, 154], [158, 171], [149, 184], [142, 192], 18],
  [[142, 192], [134, 201], [121, 201], [xL(185), 185], 20],
  [[xL(185), 185], [xL(177), 177], [xL(170), 170], [xL(162), 162], 12],
]);

const BB_RM = polyBBox(POLY_RIM);
const BB_B1 = polyBBox(POLY_BACK1);
const BB_B2 = polyBBox(POLY_BACK2);
const BB_T1 = polyBBox(POLY_TURN1);
const BB_T2 = polyBBox(POLY_TURN2);
const BB_T3 = polyBBox(POLY_TURN3);

// Frameless variant softens top-left & bottom-left corners of turn 1 and aligns middle & bottom turns strictly along the right V-cone tangent
const FL_POLY_BACK2 = evalBezierChain([
  [[166, 123], [142, 133], [116, 144], [98, 158], 20],
  [[98, 158], [101, 163], [104, 168], [107, 172], 8],
  [[107, 172], [126, 158], [143, 147], [158, 139], 20],
  [[158, 139], [160.8, 133.4], [163.6, 127.8], [166, 123], 8],
]);
const FL_POLY_TURN1 = evalBezierChain([
  [[51.5, 64.8], [46.7, 55.5], [50.2, 51.5], [58.5, 51.5], 16],
  [[58.5, 51.5], [73.5, 51.5], [85.5, 56.7], [90.2, 67.2], 18],
  [[90.2, 67.2], [99.2, 87.1], [110, 96], [128, 97], 24],
  [[128, 97], [152, 98], [184, 76], [216, 50], 26],
  [[216, 50], [202, 86], [174, 116], [138, 123], 26],
  [[138, 123], [120.6, 126.1], [105.6, 124.2], [93.1, 119], 16],
  [[93.1, 119], [82.9, 114.7], [71.1, 102.5], [65.2, 91], 18],
  [[65.2, 91], [60.6, 82.3], [56.1, 73.5], [51.5, 64.8], 12],
]);
const FL_POLY_TURN2 = evalBezierChain([
  [[xL(124), 124], [106, 140], [148, 134], [185, 109.5], 24],
  [[185, 109.5], [170.5, 136.5], [149, 156], [126, 160], 24],
  [[126, 160], [108, 162], [95, 154], [xL(144), 144], 18],
  [[xL(144), 144], [xL(137), 137], [xL(131), 131], [xL(124), 124], 8],
]);
const FL_POLY_TURN3 = evalBezierChain([
  [[xL(162), 162], [118, 174], [142, 170], [161.5, 155], 20],
  [[161.5, 155], [153, 171], [147, 183], [142, 192], 18],
  [[142, 192], [134, 201], [121, 201], [xL(185), 185], 20],
  [[xL(185), 185], [xL(177), 177], [xL(170), 170], [xL(162), 162], 12],
]);
const FL_BB_B2 = polyBBox(FL_POLY_BACK2);
const FL_BB_T1 = polyBBox(FL_POLY_TURN1);
const FL_BB_T2 = polyBBox(FL_POLY_TURN2);
const FL_BB_T3 = polyBBox(FL_POLY_TURN3);

const STOPS_RIM = [[0, hex('#1b2440')], [0.5, hex('#2a3761')], [1, hex('#1b2440')]];
const STOPS_T1 = [[0, hex('#5875c4')], [0.45, hex('#86a9fa')], [0.82, hex('#d4e5ff')], [1, hex('#f6f9ff')]];
const STOPS_T2 = [[0, hex('#4f6ab8')], [0.48, hex('#88abfc')], [1, hex('#f0f6ff')]];
const STOPS_T3 = [[0, hex('#4862ad')], [0.52, hex('#84a8fa')], [1, hex('#eaf2ff')]];

const FL_STOPS_B1 = [[0, hex('#2a4ba6')], [1, hex('#4571e3')]];
const FL_STOPS_B2 = [[0, hex('#244194')], [1, hex('#3d65cf')]];
const FL_STOPS_T1 = [[0, hex('#4472e6')], [0.45, hex('#689cff')], [0.82, hex('#87b8ff')], [1, hex('#9ec8ff')]];
const FL_STOPS_T2 = [[0, hex('#3c67d6')], [0.48, hex('#6295fc')], [1, hex('#95c1ff')]];
const FL_STOPS_T3 = [[0, hex('#355cc7')], [0.50, hex('#5a8df7')], [1, hex('#8cb9ff')]];

function sampleFramedMaster(px, py, aaWidth = 1.0) {
  const halfAA = aaWidth * 0.5;
  const cov = (sd) => clamp(0.5 - sd / aaWidth);

  const dTile = sdRoundBox(px, py, 128, 128, 116, 116, 54);
  if (dTile > halfAA + 0.5) return [0, 0, 0, 0];
  const tileAlpha = cov(dTile);
  if (tileAlpha <= 0) return [0, 0, 0, 0];

  let col = linGrad(px, py, TILE_BB, 0, 0, 1, 1, TILE_BG_STOPS);
  const gr = Math.hypot(px - 128, py - 56) / (232 * 0.66);
  if (gr < 1) col = blendOver(col, hex('#4e64a3'), (1 - gr) * (1 - gr) * 0.28);
  const dBorder = Math.abs(dTile + 1.5) - 1.5;
  if (dBorder < halfAA + 0.5) {
    col = blendOver(col, linGrad(px, py, TILE_BB, 0, 0, 0, 1, TILE_BORDER_STOPS), cov(dBorder));
  }

  const dRM = sdPolygon(px, py, POLY_RIM, BB_RM);
  if (dRM < halfAA + 0.5) col = blendOver(col, linGrad(px, py, BB_RM, 0, 0, 1, 0, STOPS_RIM), cov(dRM) * 0.8);

  const dB1 = sdPolygon(px, py, POLY_BACK1, BB_B1);
  if (dB1 < halfAA + 0.5) col = blendOver(col, hex('#212e54'), cov(dB1) * 0.82);

  const dB2 = sdPolygon(px, py, POLY_BACK2, BB_B2);
  if (dB2 < halfAA + 0.5) col = blendOver(col, hex('#1d2747'), cov(dB2) * 0.82);

  const dT3 = sdPolygon(px, py, POLY_TURN3, BB_T3);
  if (dT3 < halfAA + 0.5) col = blendOver(col, linGrad(px, py, BB_T3, 0, 0.3, 1, 0.2, STOPS_T3), cov(dT3));

  const dT2 = sdPolygon(px, py, POLY_TURN2, BB_T2);
  if (dT2 < halfAA + 0.5) col = blendOver(col, linGrad(px, py, BB_T2, 0, 0.3, 1, 0.1, STOPS_T2), cov(dT2));

  const dT1 = sdPolygon(px, py, POLY_TURN1, BB_T1);
  if (dT1 < halfAA + 0.5) col = blendOver(col, linGrad(px, py, BB_T1, 0, 0.2, 1, 0.05, STOPS_T1), cov(dT1));

  return [col[0], col[1], col[2], tileAlpha];
}

function sampleFramelessMaster(px, py, aaWidth = 1.0) {
  const sx = (px - 128) / FRAMELESS_SCALE + FRAMELESS_CX;
  const sy = (py - 128) / FRAMELESS_SCALE + FRAMELESS_CY;
  const aa = aaWidth / FRAMELESS_SCALE;
  const halfAA = aa * 0.5;
  const cov = (sd) => clamp(0.5 - sd / aa);

  let out = [0, 0, 0, 0];

  const dB1 = sdPolygon(sx, sy, POLY_BACK1, BB_B1);
  if (dB1 < halfAA + 0.5) out = compositeOver(out, linGrad(sx, sy, BB_B1, 0, 1, 1, 0, FL_STOPS_B1), cov(dB1) * 0.96);

  const dB2 = sdPolygon(sx, sy, FL_POLY_BACK2, FL_BB_B2);
  if (dB2 < halfAA + 0.5) out = compositeOver(out, linGrad(sx, sy, FL_BB_B2, 0, 1, 1, 0, FL_STOPS_B2), cov(dB2) * 0.96);

  const dT3 = sdPolygon(sx, sy, FL_POLY_TURN3, FL_BB_T3);
  if (dT3 < halfAA + 0.5) out = compositeOver(out, linGrad(sx, sy, FL_BB_T3, 0, 0.3, 1, 0.2, FL_STOPS_T3), cov(dT3));

  const dT2 = sdPolygon(sx, sy, FL_POLY_TURN2, FL_BB_T2);
  if (dT2 < halfAA + 0.5) out = compositeOver(out, linGrad(sx, sy, FL_BB_T2, 0, 0.3, 1, 0.1, FL_STOPS_T2), cov(dT2));

  const dT1 = sdPolygon(sx, sy, FL_POLY_TURN1, FL_BB_T1);
  if (dT1 < halfAA + 0.5) out = compositeOver(out, linGrad(sx, sy, FL_BB_T1, 0, 0.2, 1, 0.05, FL_STOPS_T1), cov(dT1));

  return out;
}

function renderMaster(sampler, size = 512, ss = 4) {
  const out = new Float64Array(size * size * 4);
  const scale = 256 / size;
  const subPixelSize = scale / ss;
  const inv = 1 / (ss * ss);
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      let r = 0, g = 0, b = 0, a = 0;
      for (let sy = 0; sy < ss; sy++) {
        const py = (y + (sy + 0.5) / ss) * scale;
        for (let sx = 0; sx < ss; sx++) {
          const s = sampler((x + (sx + 0.5) / ss) * scale, py, subPixelSize);
          r += s[0] * s[3];
          g += s[1] * s[3];
          b += s[2] * s[3];
          a += s[3];
        }
      }
      const idx = (y * size + x) * 4;
      out[idx] = r * inv;
      out[idx + 1] = g * inv;
      out[idx + 2] = b * inv;
      out[idx + 3] = a * inv;
    }
  }
  return out;
}

// Area-weighted box filter from premultiplied float master to unpremultiplied 8-bit RGBA
function downsampleFromMaster(master, masterSize, dstSize) {
  const dst = new Uint8Array(dstSize * dstSize * 4);
  const ratio = masterSize / dstSize;
  for (let dy = 0; dy < dstSize; dy++) {
    const sy0 = dy * ratio;
    const sy1 = (dy + 1) * ratio;
    const iy0 = Math.floor(sy0);
    const iy1 = Math.ceil(sy1);
    for (let dx = 0; dx < dstSize; dx++) {
      const sx0 = dx * ratio;
      const sx1 = (dx + 1) * ratio;
      const ix0 = Math.floor(sx0);
      const ix1 = Math.ceil(sx1);
      let r = 0, g = 0, b = 0, a = 0, wSum = 0;
      for (let sy = iy0; sy < iy1; sy++) {
        const wy = Math.min(sy + 1, sy1) - Math.max(sy, sy0);
        for (let sx = ix0; sx < ix1; sx++) {
          const wx = Math.min(sx + 1, sx1) - Math.max(sx, sx0);
          const w = wx * wy;
          const idx = (sy * masterSize + sx) * 4;
          r += master[idx] * w;
          g += master[idx + 1] * w;
          b += master[idx + 2] * w;
          a += master[idx + 3] * w;
          wSum += w;
        }
      }
      a /= wSum;
      const o = (dy * dstSize + dx) * 4;
      if (a > 1e-5) {
        dst[o] = Math.round(clamp(r / wSum / a) * 255);
        dst[o + 1] = Math.round(clamp(g / wSum / a) * 255);
        dst[o + 2] = Math.round(clamp(b / wSum / a) * 255);
        dst[o + 3] = Math.round(clamp(a) * 255);
      }
    }
  }
  return dst;
}

// ---------------------------------------------------------------------------
// PNG & Windows Multi-Size .ICO encoders
// ---------------------------------------------------------------------------
const crcTable = new Uint32Array(256);
for (let n = 0; n < 256; n++) {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  crcTable[n] = c >>> 0;
}
function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) c = crcTable[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function pngChunk(type, data) {
  const typeBuf = Buffer.from(type, 'ascii');
  const lenBuf = Buffer.alloc(4);
  lenBuf.writeUInt32BE(data.length, 0);
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(Buffer.concat([typeBuf, data])), 0);
  return Buffer.concat([lenBuf, typeBuf, data, crcBuf]);
}
function encodePng(width, height, rgba) {
  const sig = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  const stride = width * 4 + 1;
  const raw = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y++) {
    raw[y * stride] = 0;
    Buffer.from(rgba.buffer, rgba.byteOffset + y * width * 4, width * 4).copy(raw, y * stride + 1);
  }
  return Buffer.concat([
    sig,
    pngChunk('IHDR', ihdr),
    pngChunk('IDAT', zlib.deflateSync(raw, { level: 9 })),
    pngChunk('IEND', Buffer.alloc(0)),
  ]);
}

// Standard 32-bpp BGRA DIB (BITMAPINFOHEADER + bottom-up BGRA XOR + 1-bpp DWORD-aligned AND mask)
function encodeDibFrame(size, rgba) {
  const xorSize = size * size * 4;
  const andStride = Math.ceil(size / 32) * 4;
  const andSize = andStride * size;
  const buf = Buffer.alloc(40 + xorSize + andSize);

  // BITMAPINFOHEADER (40 bytes)
  buf.writeUInt32LE(40, 0); // biSize
  buf.writeInt32LE(size, 4); // biWidth
  buf.writeInt32LE(size * 2, 8); // biHeight (doubled for XOR + AND masks)
  buf.writeUInt16LE(1, 12); // biPlanes
  buf.writeUInt16LE(32, 14); // biBitCount
  buf.writeUInt32LE(0, 16); // biCompression = BI_RGB
  buf.writeUInt32LE(xorSize + andSize, 20); // biSizeImage

  // Bottom-up BGRA XOR pixels + 1-bit AND mask
  const xorOffset = 40;
  const andOffset = 40 + xorSize;
  for (let y = 0; y < size; y++) {
    const srcRow = size - 1 - y; // bottom-up
    for (let x = 0; x < size; x++) {
      const si = (srcRow * size + x) * 4;
      const di = xorOffset + (y * size + x) * 4;
      const a = rgba[si + 3];
      buf[di] = rgba[si + 2]; // B
      buf[di + 1] = rgba[si + 1]; // G
      buf[di + 2] = rgba[si]; // R
      buf[di + 3] = a; // A
      if (a === 0) {
        const byteIdx = andOffset + y * andStride + (x >> 3);
        buf[byteIdx] |= 0x80 >> (x & 7);
      }
    }
  }
  return buf;
}

function encodeIco(frames) {
  const count = frames.length;
  const headerSize = 6 + count * 16;
  const header = Buffer.alloc(headerSize);
  header.writeUInt16LE(0, 0); // idReserved
  header.writeUInt16LE(1, 2); // idType = 1 (ICON)
  header.writeUInt16LE(count, 4); // idCount

  let offset = headerSize;
  const payloads = [];
  frames.forEach(({ size, rgba }, idx) => {
    // Windows Vista+ convention: 32-bpp ARGB DIB for <=64px, PNG for 256px
    const data = size >= 256 ? encodePng(size, size, rgba) : encodeDibFrame(size, rgba);
    const entryOffset = 6 + idx * 16;
    header[entryOffset] = size >= 256 ? 0 : size; // bWidth
    header[entryOffset + 1] = size >= 256 ? 0 : size; // bHeight
    header[entryOffset + 2] = 0; // bColorCount
    header[entryOffset + 3] = 0; // bReserved
    header.writeUInt16LE(1, entryOffset + 4); // wPlanes
    header.writeUInt16LE(32, entryOffset + 6); // wBitCount
    header.writeUInt32LE(data.length, entryOffset + 8); // dwBytesInRes
    header.writeUInt32LE(offset, entryOffset + 12); // dwImageOffset
    offset += data.length;
    payloads.push(data);
  });

  return Buffer.concat([header, ...payloads]);
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------
fs.mkdirSync(ASSETS_DIR, { recursive: true });

const activeMode = process.argv.includes('--framed') ? 'framed' : 'frameless';
const sizes = [16, 24, 32, 48, 64, 256];

function buildIcoFromSampler(sampler) {
  // Render 512x512 4x4-supersampled premultiplied float master (64 samples per 256px pixel!)
  const master512 = renderMaster(sampler, 512, 4);
  const frames = sizes.map((size) => ({
    size,
    rgba: downsampleFromMaster(master512, 512, size),
  }));
  return encodeIco(frames);
}

const framedSvg = generateFramedSvg();
const framedIco = buildIcoFromSampler(sampleFramedMaster);
fs.writeFileSync(FRAMED_SVG_PATH, framedSvg, 'utf8');
fs.writeFileSync(FRAMED_ICO_PATH, framedIco);

const framelessSvg = generateFramelessSvg();
const framelessIco = buildIcoFromSampler(sampleFramelessMaster);
fs.writeFileSync(FRAMELESS_SVG_PATH, framelessSvg, 'utf8');
fs.writeFileSync(FRAMELESS_ICO_PATH, framelessIco);

const activeSvg = activeMode === 'framed' ? framedSvg : framelessSvg;
const activeIco = activeMode === 'framed' ? framedIco : framelessIco;
fs.writeFileSync(SVG_PATH, activeSvg, 'utf8');
fs.writeFileSync(ICO_PATH, activeIco);

console.log(`Saved ${path.relative(ROOT_DIR, FRAMED_SVG_PATH)} & ${path.relative(ROOT_DIR, FRAMED_ICO_PATH)} (${framedIco.length} B)`);
console.log(`Saved ${path.relative(ROOT_DIR, FRAMELESS_SVG_PATH)} & ${path.relative(ROOT_DIR, FRAMELESS_ICO_PATH)} (${framelessIco.length} B)`);
console.log(`Activated [${activeMode}] -> ${path.relative(ROOT_DIR, SVG_PATH)} (${Buffer.byteLength(activeSvg)} B) & ${path.relative(ROOT_DIR, ICO_PATH)} (${activeIco.length} B; frames: ${sizes.join(', ')} px)`);
