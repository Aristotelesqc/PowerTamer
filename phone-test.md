# Phone test

Open this page in the GitHub app. The same diagram should appear in pictures 1, 2 and 3.

## Picture 1

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="evidence/ubuntu-node26/variants/harness-3-asis-dark.svg">
  <img alt="This text shows when the picture does not load" src="evidence/ubuntu-node26/variants/harness-3-asis-light.svg">
</picture>

<details>
<summary>Mermaid source</summary>

```mermaid
flowchart TD
    P["Application page: stable component identity and typed props"] --> M["Reviewed version manifest"]
    M --> F["Selected implementation"]
    V1["v1: accepted reference"] --> F
    V2["v2: design alternative"] --> F
    V3["Future versions"] --> F
    C["Shared contract, tokens and behavioral rules"] --> V1
    C --> V2
    C --> V3
    L["Gallery / exploratory inspector"] -. "temporary selection and comparison" .-> F
    F --> R["Actual application render"]
```

</details>

## Picture 2

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/Aristotelesqc/PowerTamer/proto/mermaid-svg-evidence/evidence/ubuntu-node26/variants/harness-3-asis-dark.svg">
  <img alt="This text shows when the picture does not load" src="https://raw.githubusercontent.com/Aristotelesqc/PowerTamer/proto/mermaid-svg-evidence/evidence/ubuntu-node26/variants/harness-3-asis-light.svg">
</picture>

## Picture 3

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="evidence/test-dark.png">
  <img alt="This text shows when the picture does not load" src="evidence/test-light.png">
</picture>

## Picture 4, tall

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="evidence/ubuntu-node26/variants/harness-4-tb-dark.svg">
  <img alt="This text shows when the picture does not load" src="evidence/ubuntu-node26/variants/harness-4-tb-light.svg">
</picture>

## Block 5, what the documents hold today

```mermaid
flowchart TD
    P["Application page: stable component identity and typed props"] --> M["Reviewed version manifest"]
    M --> F["Selected implementation"]
    V1["v1: accepted reference"] --> F
    V2["v2: design alternative"] --> F
    V3["Future versions"] --> F
    C["Shared contract, tokens and behavioral rules"] --> V1
    C --> V2
    C --> V3
    L["Gallery / exploratory inspector"] -. "temporary selection and comparison" .-> F
    F --> R["Actual application render"]
```
