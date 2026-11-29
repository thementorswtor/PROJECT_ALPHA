# How a reference PC title manages card memory, and what it means for this runtime

A 15-minute trace of the Direct3D 12 calls of a native PC title (a RAGE-engine open-world game,
the same engine family as the console title this runtime runs) on the PC this fork is tuned for:
RTX 4060 8 GB, 16 GB of RAM, 2560x1440 with DLSS Quality, textures at their highest setting.
Recorded with Frida, 2026-11-28, one line of counters every 10 seconds (90 lines). The raw trace
stays outside the repository.

## What was measured

| | |
|---|---|
| card memory in use | **3,638 to 3,794 MB** of a 7,188 MB budget, flat for the whole 15 minutes, while the player moved between areas: a pool of fixed size, not a working set that follows the scene |
| residency calls | none recorded: no `MakeResident`, `Evict` or `SetResidencyPriority` in 15 minutes |
| budget queries | `QueryVideoMemoryInfo` 195,408 times, about **217 a second** (several per frame): it watches the budget all the time and acts on it itself |
| textures | **6,931 placed resources** in **694 heaps** of type CUSTOM (1,166 MB in all); **643 heaps under 4 MB**, 51 of 4 to 64 MB, none larger |
| partial mip chains | textures created with fewer levels than their full chain: 1 level 1,635, 6 levels 947, 7 levels 1,891, 8 levels 1,068, 9 levels 450, 10 levels 51 (of 6,931). The small levels come first; the trace counts creations, so how the larger levels arrive (a new resource with more levels replacing the first) is inferred, not seen |
| uploads | **91,271 committed UPLOAD buffers of 1 MB** in 900 s, about 100 a second: a stream of small, short-lived upload buffers, not one big staging heap |
| pipelines | **64 pipeline state objects** created in 15 minutes, 2.18 s of creation in all, at most 373 ms within one 10 s window: everything else was made before play |

## What it implies here

1. **A fixed texture pool sized from the budget at start.** The title keeps its streaming pool
   at about half the card and never lets it grow with the scene; the rest is render targets and
   headroom for other programs. This runtime's budget keeper (`crates/victory-gpu/src/budget.rs`)
   reacts to pressure once a second and shrinks textures when the card is tight; the reference
   suggests the opposite order: decide the texture pool's size once (for example half the budget
   on an 8 GB card, less the render targets the console profile needs), fill it, and evict inside
   it, so that the total never approaches the budget and the system never has to move anything
   into the PC's memory (the device losses of 2026-11-28 began exactly there).
2. **Smallest levels first.** A texture is usable as soon as its small levels are in; the large
   levels are what the pool trades. This runtime's mip drop (`VICTORY_TEXTURE_MIP_DROP`, levels
   left out of new host copies of large textures) and held levels (`VICTORY_HELD_LEVELS`) are the
   same idea; the reference makes it the normal path, not a reaction to pressure: create with the
   small levels, add the large ones when the pool has room and the texture is near.
3. **Many small heaps, no residency calls.** Heaps under 4 MB keep fragmentation and the cost of
   freeing low, and the title manages what lives where by creating and releasing, not by
   `Evict`/`MakeResident` (whose cost and paging this runtime has also seen). The texture pool's
   blocks (`VICTORY_TEXTURE_POOL`) can follow that shape: small blocks, freed whole.
4. **A ring of small upload buffers.** About a hundred 1 MB upload buffers a second suggests
   short-lived staging per transfer; for this runtime that means staging in small pieces that are
   recycled when their fence passes, rather than large staging allocations that hold the PC's
   commit (the 16 GB PC's crashes come from committed and locked RAM, not from the card).
5. **Pipelines before play.** 64 creations in 15 minutes is what `victory preload` and the
   pipeline library aim at: a run that compiles during play is a run that stutters.

These are directions for the memory work, not measurements of this runtime; each needs its own
A/B on the bench (docs/effects-candidates.md, "Verification plan", for the method).
