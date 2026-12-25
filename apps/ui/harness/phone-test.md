# Phone test

Open this page in the GitHub app. The same diagram should appear four times.

## Picture 1

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../../docs/.mermaid/phone-test-dark.svg">
  <img alt="This picture did not load" src="../../../docs/.mermaid/phone-test-light.svg">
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
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/Aristotelesqc/PowerTamer/mermaid-phone-test/docs/.mermaid/phone-test-dark.svg">
  <img alt="This picture did not load" src="https://raw.githubusercontent.com/Aristotelesqc/PowerTamer/mermaid-phone-test/docs/.mermaid/phone-test-light.svg">
</picture>

## Picture 3

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../../docs/.mermaid/phone-test-dark.png">
  <img alt="This picture did not load" src="../../../docs/.mermaid/phone-test-light.png">
</picture>

## Picture 4

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/Aristotelesqc/PowerTamer/mermaid-phone-test/docs/.mermaid/phone-test-dark.png">
  <img alt="This picture did not load" src="https://raw.githubusercontent.com/Aristotelesqc/PowerTamer/mermaid-phone-test/docs/.mermaid/phone-test-light.png">
</picture>

## Today, without a picture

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
