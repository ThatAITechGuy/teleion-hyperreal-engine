# Guard v3 realism audit: an older image score rated 12 renders 6.27 points too high on average

We checked 12 rendered stills with two automatic realism checkers. The older one, Guard v2, averaged 94.01 out of 100. The newer one, Guard v3, averaged 87.75. That is a gap of 6.27 points.

## Why the older score was too generous

The older score rewarded dark scenes. It also missed mirror-sharp floors, clipped highlights and paper-thin glass. Six of the 12 renders were flagged as dark.

## What the newer checker adds

Guard v3 tests edge glare, floor reflections, contact shadows and glass thickness. It is MIT code in Python and WebAssembly. Five renders passed, seven got a warning and none failed.

## What to do with this

When you tune images against one score, audit it with a second one and look at the pictures yourself. Guard v3 also reads only pixels, so it can't see wrong sizes or bad modeling.

[Full table for all 12 renders](../phase36-physical-realism-thickness-refraction-styles-20261231/guard_v3_physical_realism/GUARD_V3_REALISM_GAP_AUDIT.md)

Checked 31 December 2026.
