export interface Props {
  values: number[];
  position: number;
  demand: number;
  label: string;
  xs?: number[];
  smooth?: boolean;
  selected?: number;
  onInsert?: (x: number, y: number) => void;
  onMove?: (index: number, x: number, y: number) => void;
}
