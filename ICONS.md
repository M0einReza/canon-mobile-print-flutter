# Canon Mobile Print — Icon Specification (`ICONS.md`)

- **Origin:** Custom One UI Dark rounded-outline icon set derived from `OneUiColors` (`#17171A` card surface, `#3E91FF` accent, `#FAFAFC` text) and `OneUiChip` / `OneUiSolidButton` rounded corners (`14–16px`).
- **Rules:**
  - **Canvas:** `18×18` (`viewBox="0 0 18 18"`), live area `2..16` (2px safe padding; points may touch `1.5` for optical balance).
  - **View:** Straight-on 2D orthogonal.
  - **Construction:** Stroked paths (`fill="none"`), uniform weight `1.75` (`1.75px` at 18px display size, matching `w600` 12.5–13px label stems).
  - **Ends and corners:** Round caps (`stroke-linecap="round"`), round joins (`stroke-linejoin="round"`), rounded corner radii `1.5–2.2` on rectangular bodies.
  - **Tones:** Single flat `currentColor` (`#FAFAFC` / `#3E91FF` / `#000000` depending on button surface).
  - **Minimum gap:** At least `1.5` viewBox units between parallel strokes or interior cut-outs so edges never bleed at 16–18px.
- **Sizes:** Displayed at `16px` inside `OneUiStepper` and `OneUiChip`, and `18px` inside `OneUiSolidButton`. All icons share the `18×18` master canvas and are mirrored natively in `lib/ui/widgets/app_icons.dart` via `CustomPainter` (no `flutter_svg` dependency required).
- **Neighbors:** `printer.svg`, `zoom-in.svg`, `folder.svg`, `usb.svg`.
