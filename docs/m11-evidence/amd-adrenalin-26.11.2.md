# AMD Software: Adrenalin Edition 26.11.2: the published versions (D846)

The source of the AMD driver versions minwine answers with (D846). This is a
published page, not an observation of a Windows host: no native AMD run
exists.

- **URL:** https://www.amd.com/en/resources/support-articles/release-notes/RN-RAD-WIN-26-11-2.html
- **Fetched:** 2026-12-13
- **Page header:** "AMD Software: Adrenalin Edition 26.11.2 Driver Release Notes"
  (page last updated November 18th, 2026)
- **sha256 of the HTML fetched:** `c8d3bd9f082dbf204aeaa1a1e96cdebf04454e0a7c7689bd06e089a685bfc563`
  (the HTML itself is not filed: it is AMD's copyrighted page)

## The excerpt, section "Packaged Contents", verbatim

> AMD Software: Adrenalin Edition 26.11.2 Driver Version 26.20.29.02 for Windows® 10 and Windows® 11 (Windows Driver Store Version 32.0.32029.2010).
>
> AMD Software: Adrenalin Edition 26.11.2 Driver Version 25.10.45.29 for Windows® 10 and Windows® 11 (Windows Driver Store Version 32.0.21045.29003).
>
> Ryzen™ AI NPU MCDM Driver version 32.00.20102.4480 (Date: 2026-10-03).

The page lists the RX 9070 / 9060 / 9050 series, the RX 7000, 6000 and
5000 series, and Ryzen processors with Radeon graphics as compatible, and
offers the download under "Systems with RDNA series graphics products".

## What minwine takes from it

| value | minwine's use |
|---|---|
| 26.11.2 | `ADLVersionsInfoX2.strCrimsonVersion`; the class key's `RadeonSoftwareVersion` |
| 26.20.29.02 | `ADLVersionsInfo(X2).strDriverVer`; the class key's `ReleaseVersion` |
| 32.0.32029.2010 | the class key's `DriverVersion` |

The second package (25.10.45.29, 32.0.21045.29003) is not used; the page
does not say which products it is for.

## Not published

The page gives no driver date, so the class key has no `DriverDate` or
`DriverDateData` (D846). It gives no Catalyst version or web link, so
`strCatalystVersion` and `strCatalystWebLink` are empty.
