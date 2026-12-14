export interface Props {
  xs: number[];
  values: number[];
  smooth: boolean;
  position: number;
  demand: number;
  label: string;
  text: {
    point: string; x: string; y: string; add: string; remove: string;
    degrees: (v: number) => string; percent: (v: number) => string;
    error: (min: number, max: number) => string;
  };
  onChange: (xs: number[], values: number[]) => void;
}
