<p align="center">
  <img src="assets/doge-banner.png" alt="Doge Language" width="720">
</p>

<h1 align="center"><code>.doge</code></h1>

<p align="center"><em>much type &middot; very safe &middot; wow</em></p>

---

## The mark

A pixel-art portrait of the doge meme head (Kabosu): head turned slightly left, side-eye, raised brow spots and a smirk. It is a 48×48 grid of `<rect>`s with `shape-rendering="crispEdges"`, so it stays sharp at every size and reads as the doge from 32 px up.

<p align="center">
  <img src="assets/doge-mark.svg" alt="Doge mark" width="160">
  &nbsp;&nbsp;&nbsp;&nbsp;
  <img src="assets/doge-lockup-horizontal.svg" alt=".doge lockup" height="120">
</p>

## Palette

| Role | Hex |
| --- | --- |
| Fur light / base / shade / outline | `#E8C58A` `#D9A964` `#C28E4B` `#9E6E38` |
| Cream light / shade / deep shade / outline | `#F6EDD6` `#EADDB9` `#D3C095` `#B49B6B` |
| Ink (eyes, nose, mouth) | `#1F1C1A` |
| Lip line / nose top | `#43372D` |
| Inner ear | `#6B4B2E` |
| Nose and eye sheen | `#6E675F` |
| Eye white | `#F2EEE4` |
| Banner background | `#EBDCBF` |
| Wordmark dot / word | `#43372D` `#D9A964` |

## Files

```
assets/
├── doge-mark.svg                 # primary mark (transparent)
├── doge-lockup-horizontal.svg    # mark + ".doge" wordmark
├── doge-banner.png               # README / social banner
└── favicon.svg                   # favicon (vector)
Icon Exporter.html                # generates every PNG + favicon.ico
```

## Generating the raster icons

Open **`Icon Exporter.html`** in any browser and hit **Download everything**. It renders each icon from the pixel grid of `assets/doge-mark.svg` and gives you:

- `favicon.ico` (16 · 32 · 48) and `favicon-16/32/48/64.png`
- `apple-touch-icon.png` (180), `icon-192.png`, `icon-512.png`
- `doge-avatar-512.png` / `doge-avatar-1024.png` — square tile for the GitHub org avatar
- `doge-mark-1024.png` — transparent hi-res mark

## Favicon setup

Drop the files at your site root and add:

```html
<link rel="icon" href="/favicon.ico" sizes="any">
<link rel="icon" type="image/svg+xml" href="/favicon.svg">
<link rel="apple-touch-icon" href="/apple-touch-icon.png">
```
