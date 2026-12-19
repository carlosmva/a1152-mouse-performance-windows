import type { Curve } from './models';

export interface Point { x: number; y: number; }
export interface TrackingSettings { pointerSpeed: number; curve: Curve; }
export interface TraceResult {
  score: number;
  error: number;
  bias: number;
  coverage: number;
}

export function guideRadius(width: number, height: number): number {
  return Math.min(width, height) * 0.32;
}

export function measureTrace(points: Point[], width: number, height: number, circle: boolean): TraceResult {
  const cx = width / 2;
  const cy = height / 2;
  const radius = guideRadius(width, height);
  let distance = 0;
  let error = 0;
  let bias = 0;
  let sectors = 0;
  let left = width;
  let right = 0;
  for (let i = 1; i < points.length; i++) {
    const a = points[i - 1];
    const b = points[i];
    const length = Math.hypot(b.x - a.x, b.y - a.y);
    if (!length) continue;
    const x = (a.x + b.x) / 2 - cx;
    const y = (a.y + b.y) / 2 - cy;
    const offset = circle ? Math.hypot(x, y) - radius : y;
    // Weight by distance, not sample count: slowing down on a good arc shouldn't improve the score.
    distance += length;
    error += length * Math.abs(offset);
    bias += length * offset;
    if (circle) {
      // Count distinct arcs so backtracking or scribbling at the center isn't a full lap.
      if (offset > -radius * 0.75) {
        const sector = Math.floor((Math.atan2(y, x) / Math.PI + 1) * 12) % 24;
        sectors |= 1 << sector;
      }
    } else {
      left = Math.min(left, a.x, b.x);
      right = Math.max(right, a.x, b.x);
    }
  }
  let arcs = 0;
  for (; sectors; sectors &= sectors - 1) arcs++;
  const fraction = circle ? arcs / 24 : (right - left) / (width * 0.84);
  const coverage = Math.max(0, Math.min(100, Math.round(fraction * 100)));
  const mean = distance ? error / distance : 0;
  return {
    coverage, error: Math.round(mean * 10) / 10, bias: distance ? bias / distance : 0,
    score: Math.max(0, Math.round(100 - mean * 2.2)),
  };
}

export function recommend(result: TraceResult, current: TrackingSettings, circle: boolean): TrackingSettings | null {
  if (result.coverage < 90 || result.score >= 85) return null;
  const { pointerSpeed, curve } = current;
  // Change one variable at a time so a second trace can isolate its effect.
  if (curve !== 'flat') return { pointerSpeed, curve: 'flat' };
  const inside = circle && result.bias < -result.error * 0.6;
  const step = result.score < 60 ? 2 : 1;
  const speed = Math.max(1, Math.min(20, pointerSpeed + (inside ? step : -step)));
  return speed === pointerSpeed ? null : { pointerSpeed: speed, curve };
}
