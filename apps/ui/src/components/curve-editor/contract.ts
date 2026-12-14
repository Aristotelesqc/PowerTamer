export interface Props {
  values: number[];
  position: number;
  demand: number;
  label: string;
  labels: string[];
  bounds: (low: number, high: number) => string;
  format: (value: number) => string;
  onChange: (values: number[]) => void;
}
