export interface Props {
  values: number[];
  position: number;
  demand: number;
  label: string;
  onMove?: (index: number, value: number) => void;
}
