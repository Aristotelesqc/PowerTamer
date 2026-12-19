export interface PreviewPoint {
  temperature: number;
  demand: number;
}

export interface Props {
  label: string;
  /** Demand in percent for a temperature in degrees. The caller owns the maths; the component only draws. */
  sample: (temperature: number) => number;
  /** Operating point: the input temperature and the demand it produces. Null when unavailable. */
  temperature: number | null;
  demand: number | null;
  /** Optional editable-curve handles, drawn as passive dots. */
  points?: readonly PreviewPoint[];
}
