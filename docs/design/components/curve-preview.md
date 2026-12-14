# CurvePreview

Stable ID `curve-preview`. The exploratory application selects v1 at build time. The public facade accepts the following controlled props.

```ts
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
```

Run the hardware-spaces Chrome contract and the stable bundle exclusion test. The component receives display data and callbacks only.
