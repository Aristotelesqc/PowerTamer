// A CSS <time> value as milliseconds. The release build's CSS minifier rewrites `600ms` as
// `.6s`, so a token read back from a computed style can carry either unit. Returns NaN for
// anything that is not a single number followed by `ms` or `s`.
export function cssTimeMs(value: string): number {
  const match = /^([+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)(ms|s)$/i.exec(value.trim());
  const [, number, unit] = match ?? [];
  if (number === undefined || unit === undefined) return Number.NaN;
  const amount = Number(number);
  return unit.toLowerCase() === 's' ? amount * 1000 : amount;
}
