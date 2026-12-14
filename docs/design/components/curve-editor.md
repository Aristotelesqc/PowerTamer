# CurveEditor

Stable ID `curve-editor`. The exploratory application selects v1 at build time. The public facade accepts the following controlled props.

```ts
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
```

Run the hardware-spaces Chrome contract and the stable bundle exclusion test. The component receives display data and callbacks only.

The focused editing surface includes an output readout and labeled percentage and temperature axes; pointer coordinates still follow the plot's SVG transform. Keep the numeric entry path available at narrow widths and enlarged text.
