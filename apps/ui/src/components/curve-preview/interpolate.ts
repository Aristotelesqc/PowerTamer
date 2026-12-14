// Monotone Hermite interpolation. Zero slopes at plateaus prevent overshoot.
export function sample(xs: number[], ys: number[], x: number, smooth: boolean): number {
  const last = xs.length - 1;
  if (x <= xs[0]!) return ys[0]!;
  if (x >= xs[last]!) return ys[last]!;
  const i = xs.findIndex(v => v > x) - 1;
  const width = xs[i + 1]! - xs[i]!;
  const t = (x - xs[i]!) / width;
  const delta = ys[i + 1]! - ys[i]!;
  if (!smooth) return ys[i]! + delta * t;
  function slope(j: number) {
    return (ys[j + 1]! - ys[j]!) / (xs[j + 1]! - xs[j]!);
  }
  function tangent(j: number) {
    if (j === 0 || j === last) return 0;
    const a = slope(j - 1);
    const b = slope(j);
    return a * b <= 0 ? 0 : 2 * a * b / (a + b);
  }
  return ys[i]! + delta * t * t * (3 - 2 * t) +
    width * t * (1 - t) * ((1 - t) * tangent(i) - t * tangent(i + 1));
}
