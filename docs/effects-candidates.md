# Optional effects: which pipelines draw them, and how each could become a setting

Research for granular graphics settings (2026-11-28). Everything here was found offline, from
one PC's pipeline book and shader containers (RTX 4060 8 GB, Series S profile, the launcher's
switches); **nothing has been run yet**. Every candidate below is a hypothesis until the
[verification plan](#verification-plan) has run it.

Hashes are the 16 digits a run's log names a shader by and `VICTORY_LEAVE_OUT` takes (the first
8 bytes of the BLAKE3 of the title's container). Effects are described in our own words; the
title's own program names are on your PC only (`victory pipelines`, below).

## How the table was made

1. **The pipeline book** (`known-pipelines.bin`, `known-shaders.bin`, written by runs with
   `VICTORY_PIPELINE_BOOK=1`, which the launcher sets) holds every pipeline the title created
   (88,616 here), its shaders and its graphics state; `early-pipelines.txt` names the 3,360 that
   runs drew with.
2. **Every container names its entry point** (`PSV0`, runtime info 3), so each pipeline's
   programs are known by name without any other source. `victory pipelines` lists them with the
   render targets' formats, depth, blend, passes over the screen, and what the console code does
   (`victory_shader::survey`: samples, loads, writes, 3D images, loops, shared memory, exports).
3. **A named dump the user made** of the title's shader archives (file names carry the effect
   file's name as well) was joined by content: hashing each dumped file the way the runtime keys a
   shader matched **19,058 of the 19,143** containers the runtime had seen, with no name that
   disagrees with the container's own. The effect file's name settled the uncertain cases (the
   ray-marched passes thought to be reflections belong to the in-scattering system; the tiled
   "volumetrics" with the water's light belong to the water). `victory pipelines --names <dump>`
   does the join on any PC; its output never leaves the PC.
4. Effects were guessed from the names (a keyword table in `apps/victory/src/pipelines.rs`), then
   each candidate was read pipeline by pipeline.

What cannot be known offline: **which resources a pass reads and writes**. The book records the
pipeline, not the bindings. For graphics passes the state tells a lot (a pass that blends
additively onto its target only adds; one with blending off writes a whole target that something
else reads). For compute passes it does not: whether a pass writes in place or into a target a
later pass reads is a question for a capture (`VICTORY_CAPTURE_FRAMES`, draws traced at debug
level) or for the A/B runs below.

### Tooling

```text
victory pipelines [--dir <pipelines folder>] [--used] [--name <part>]... [--shader <hash>]...
                  [--effect <effect>]... [--tsv | --summary] [--names <named dump>]... [--map <file>]
```

- default: one block per pipeline (key, drawn or not, effect guess, `stage:hash:entry`, targets,
  depth, blend, topology, inputs, `screen` for a pass over the screen, traits per shader);
- `--summary`: per effect, its programs with their hashes (`*` drawn with);
- `--names`: adds the dump's names (matched by content);
- `--map <file>`: writes the effects map the runtime reads (`VICTORY_EFFECTS_MAP`, below).

The default folder is the configured cache's `pipelines`; VILauncher's is
`%LOCALAPPDATA%\VILauncher\cache\<project>\pipelines`. Write outputs to the ignored `out/` folder.

## Mechanisms

| mechanism | what the runtime does | right for | state |
|---|---|---|---|
| **skip** | drops the draw or dispatch (`VICTORY_LEAVE_OUT=<hash>`, `VICTORY_LEAVE_OUT_NAMES=<part of an entry point>`) | passes that only add onto a target (additive or alpha blend), and producers whose consumer tolerates a target that keeps its last contents or its clear | hashes: in every build; names: **new, this branch** |
| **live off** | the same, switchable while the title runs: an effects map gives each shader its effect's bit, a pipeline carries the bits, a draw is dropped while one of them is off | the F1 graphics panel, A/B in one scene | **new, this branch** (`VICTORY_EFFECTS_MAP`, `VICTORY_EFFECTS_OFF`; `VICTORY_LEAVE_OUT_AB` + `VICTORY_AB`) |
| **substitute** | builds the host pipeline with another of the title's own programs (same stage, same effect file, same targets) | passes that have a "without this effect" sibling the title itself ships: the final composite has one without motion blur; the temporal resolve has one without the depth-of-field mask | proposed |
| **neutral fill** | in place of the dispatch, clears the pass's output to the value that means "no effect" (0 in-scattering, 1 transmittance, 1 visibility, 0 bloom) | producers whose output is read later: ambient occlusion, volumetric gathers, bloom, distant shadows | proposed |
| **passthrough copy** | in place of a full-screen pass that reads the picture and writes a new one, copies its input to its output | copy-through passes: lens distortion, motion blur's resolve, a separate heat-haze apply | proposed |
| **downscale** | the pass renders into a smaller target | see [Rendering at reduced resolution](#rendering-at-reduced-resolution): generally not feasible | not proposed |

## Candidates

"Drawn" counts the pipelines runs drew with (variants the title did not use here are listed only
where they matter). Confidence is in the identification; the visual result is a prediction.

### Heat haze (and the in-scattering it is applied with)

| | |
|---|---|
| hashes | `731a39171b568298` indirect apply of in-scattering diffusion and haze (compute; **left out by default**); `2c2075d881142585` the direct variant of the same apply (compute, **drawn even with the default**); `0ae87df57872cddb` haze mask (screen pass, rgba8, blend off); `a9f81cb27f8acf70` mask dilate (screen pass, bgra8, blend off). Not drawn here: four early-composite haze variants (`82d44f765c54eb89`, `2ec90dde3a54bd61`, `1965252b040ab7a1`, `6866a329e6c04b06`) and an underwater one (`b2df6d3e752b4000`) |
| evidence | names; the apply programs sample 19 times and write 3 to 4 images; the default's left-out pass is never marked drawn (a pipeline left out is never noted as used, so it is missing from `early-pipelines.txt` by construction) |
| finding | the F1 item "HEAT HAZE AND DECAL DEFRAG" leaves out only the indirect variant; the direct one runs. Both also apply the in-scattering's diffusion (the softening of distant light in fog), so leaving them out takes some of the fog's look along with the haze |
| left out | apply passes: no haze, slightly harder distant fog. Mask and dilate: separate targets the apply reads; left out, they keep their last contents (a frozen shimmer where haze was) or a clear |
| mechanism | skip both apply variants (`fx-heathaze-all` measures it); do not skip the mask passes alone |
| risk / confidence | low for the apply passes / high |

### Motion blur

| | |
|---|---|
| hashes | `51e19585b4753814` velocity and depth downsample (compute); `c19a0b6c544d5e78` low-resolution blur (rgba16f, blend off); `e2074561159aaa87` neighbourhood pass (rgba16f, blend off). Final composite: `7c649c422f6208e4` with motion blur and `6318f669e4f17d65` without it (and their film-grain pair `21da915f3071c7a5` / `5970ee6dbc47ec61`), all drawn, same vertex shader and target. The title also ships a passthrough of its own for this chain (`690007912e19408e`, not drawn here) |
| evidence | names, targets; both composite variants appear in the drawn list, so the title already switches between them |
| left out | the blur passes write targets the composite reads: skipped alone, the composite with motion blur mixes in stale blur (ghosting) |
| mechanism | **substitute** the composite with its no-motion-blur sibling, then skip the three blur passes. Look first for the title's own motion-blur option in its settings menu: the composite switch suggests one |
| risk / confidence | high if skipped alone, low with the substitute / high |

### Depth of field

| | |
|---|---|
| hashes | `291822a279c07067` tile classification (compute); `f987c56098b9faff` colour and circle-of-confusion downsample (rgba16f); autofocus depth reductions `4996d173208d83eb`, `c3ed1564a33b2649` (also feed the lens parameters); the temporal resolve has a depth-of-field-aware variant `c89f7bd38af4f529` beside the plain `6529806404cec985` (both drawn) |
| evidence | names; the gather itself was never drawn in these runs: depth of field appears to run only in some scenes (cutscenes, aiming) |
| left out | classification and downsample: stale tiles if the gather runs |
| mechanism | substitute the depth-of-field-aware temporal resolve with the plain one; skip classification and downsample. Low priority: little cost in gameplay |
| risk / confidence | medium / high |

### Bloom and glare

| | |
|---|---|
| hashes | compute downsamples `93cbd0fbe56c13e3`, `78f54f95839e3adf` (from the temporal history), `84cab312955c0693` (with the optical mask); bright pass `a1f08b8b7d514a39`, downsample `98bd9f9ae5f9c7e3`, upsample `5460ce5f3b925eee` (alpha blend onto the chain), glare blur `d141233c6ef29641` (additive); all r11g11b10f |
| left out | glare blur alone: glare streaks gone, nothing else (additive). The chain: the composite reads the bloom texture; skipped, it keeps its last contents (a frozen glow that does not follow the camera) |
| mechanism | glare: skip. Bloom: neutral fill (clear the bloom result to black), or leave it: the chain already works on small mips and costs little |
| risk / confidence | glare low, chain high if skipped / high |

### Lens effects

| | |
|---|---|
| hashes | lens distortion `5c17e1c5b8bbec23`, `9932994fa054f8b4` (rgb10a2, blend off: a full copy of the picture through the lens); flare mask `4273011b11446435` (writes an image, no target); lens parameters `2bfdc19dc1f25b3a` (one thread) |
| left out | the distortion pass writes the next picture in the chain: skipped, the screen shows a stale or black picture. Flare mask: flares lose their occlusion test |
| mechanism | **passthrough copy** for the distortion pass (input to output); keep the parameters |
| risk / confidence | high if skipped / high |

### Ambient occlusion (screen-space bent cones for indirect light)

| | |
|---|---|
| hashes | `117143a278e9a631` checkerboard bent cones (compute, 9 samples, 6 loads, 3 writes); `3811b0734e389cd6` disocclusion dilate |
| left out | the indirect diffuse light reads the cones: stale cones smear behind moving objects |
| mechanism | neutral fill (unoccluded); already checkerboarded, so the saving is modest |
| risk / confidence | medium / high |

### Volumetric light, fog and the sky's scattering

| | |
|---|---|
| hashes | light beams that blend additively: spot-light cones `15c34c906ac8b908` (three rgba16f targets) and underwater `5034b73086ccafec`, sun scattering `758649b5598455c8`. Ray-marched in-scattering: 32 gather variants for local lights and 32 for the rest (each about 34 KB of code, 3D, cube and array images, loops), two reconstructions (`d9978c76c746d809`, `982f3cccd5c04294`). Froxel fog: local-light in-scattering volume `b7de1a805fbbac3c`, fog volume clusters `7ddd1b511732d145`, scattering volume `e10bafd88a7467ad`, fog volume proxies `c3f65a5eb6b8cbb3`; sky LUTs `545138fdb1d94e1b`, `a4b6503d37087340` |
| left out | beams: gone cleanly (additive). Gathers and volumes: the deferred apply (which also applies the lighting, so it can never be left out) reads them; skipped, the fog keeps its last pattern (frozen fog that does not follow lights) |
| mechanism | beams: skip. Gathers: neutral fill (0 in-scattering, 1 transmittance) for "no volumetrics", or keep them; the gathers are the likeliest heavy cost of this group, measure first (`fx-volgather-off` as a probe, live A/B) |
| risk / confidence | beams low; gathers high if skipped / high (effect file confirmed by the dump) |

### The water's light in its volume

| | |
|---|---|
| hashes | `5dc3b25986622949`, `6f225b641c5b0708` (tiled, with local lights), temporal `c7fd991b910dc7fe`, portals `a10179ab7eda0dc3`, `0dec87e3f4dc77a5` |
| finding | already a switch: `VICTORY_WATER_LIGHT=0` on 32-lane hosts (`pipeline/make.rs`); the water is darker and bluer without it |
| mechanism | skip (as today) |
| risk / confidence | low (measured on another PC: 25 to 30 fps) / high |

### Shadows

| | |
|---|---|
| sun shadow maps | 618 drawn pipelines of depth-only cascade draws (mesh shaders into d16, depth bias) plus 18 compute tiled cascade renders; a compute pass of the same shadow system clears the raster (`0c028454b58543f0`, drawn in every run; that it runs every frame is to be confirmed) |
| left out | if the clear runs every frame, the maps stay cleared: no sun shadows at all, everything lit (flat look); the biggest saving of any single setting is likely here (hundreds of draws a frame) |
| mechanism | skip by name (`VICTORY_LEAVE_OUT_NAMES`, no list of hashes covers hundreds of variants). A lighter "low shadows" needs per-draw culling of the far cascades (by viewport inside the atlas): proposed below |
| distant shadows | ray-traced: traces `a1b20bc47e3c9597`, `e8c962358d862e3f`, `17829ac71aab4e8d`, `afeea48bbb9913ad`, half-resolution depth copy `d2f4f8e0e2610d8c`, final upsample `0275bde6a28e48ad`. Without the structure builder every ray misses (`VICTORY_RT_MISS`), so these already shade nothing: their cost buys no picture. Skipping the traces leaves their output as last written (it said "lit" everywhere): neutral in practice, to be confirmed |
| ray-traced local shadows | `0873f80dd84a3c5c`, `559d9f0184e15fe3`: as the distant ones |
| local light shadows | caster culling `764ca63daec9c616`, `87bf9e3f2bf2f052`: skipped, the casters' indirect arguments are stale (no shadows or frozen ones): probe only |
| screen shadow mask | mask generation and denoise (`5cf00dc39042edaf`, `0a5ecfee6b79e13b`, `0ea6fac38d096770`): never skip, the lighting reads the mask |
| particle shadows | `84115dd138edbac6`, `a78e8c4f764dc28c`, `54392d79b677ffcd`, `787f4244fa1bac01`: skip, low value either way |
| risk / confidence | sun maps low-medium, distant/RT low, local high / high |

### Reflections

| | |
|---|---|
| planar mirror pass | 125 drawn pipelines (its own mesh, material, sky, volumetric and temporal programs) |
| screen-space | ray pre-passes `7168dd781ca7efb9` (opaque) and `11276d0c8bbe180a` (water); the rest of the tracing runs in the ray-tracing system, whose rays all miss without the builder |
| left out | mirror pass: mirrors keep their last picture or black. Pre-passes: tracing tiles stale |
| mechanism | mirror pass: skip by name, measure; screen-space: probe only |
| risk / confidence | medium / high (mirror), medium (screen-space chain) |

### Particles

| | |
|---|---|
| hashes | 59 drawn particle draw pipelines (pixel programs of one family), simulation and lighting-atlas compute passes (about 20) |
| left out | draws: no smoke, fire, dust or sparks. That hides gameplay information (fire, explosions): not an "off" setting |
| mechanism | none offered; a "reduced" setting would need the title's own particle budget |
| risk / confidence | gameplay risk / high |

### Grass and foliage

| | |
|---|---|
| hashes | grass instance culling `9209777e8face9dd` (compute, writes the draws' indirect arguments); tree culling (5 variants), bush g-buffer draws (9 variants); trail and flattening maps (31 pipelines) |
| left out | culling: the grass draws keep stale arguments (frozen or missing grass, possibly garbage). Trails: grass and snow no longer bend under feet (cheap either way) |
| mechanism | none safe for density: fewer instances needs the title's own density setting. Trails: skip by name, low value |
| risk / confidence | high (culling) / high |

## Runtime changes

### In this branch (behind switches, off by default, unit-tested)

- `VICTORY_LEAVE_OUT_NAMES=<part of an entry point>[,..]`: leave out by name (any case), read
  from each container's `PSV0`. Names survive title updates, which change every hash.
- `VICTORY_LEAVE_OUT_AB=<hash or part of a name>[,..]` with `VICTORY_LEAVE_OUT_AB_ON` (on unless
  `0`): left out while the switch is on; with a diagnostics build and
  `VICTORY_AB=<seconds>,VICTORY_LEAVE_OUT_AB_ON` the effect goes off and on by turns in one run.
- `VICTORY_EFFECTS_MAP=<file>` and `VICTORY_EFFECTS_OFF=<effect>[,..]`
  (`crates/victory-gpu/src/pipeline/effects.rs`): an effects map made on the user's PC
  (`victory pipelines --map`, never committed: it names the title's shaders) gives each effect a
  bit; `effects::set_off(effect, off)` turns one off or on while the title runs (one atomic load
  per draw). This is what an F1 graphics panel would call; nothing calls it yet. The map's effect
  groups are the keyword guess: the panel should offer only effects that passed the A/B runs, and
  map them to the curated sets of this document, not to whole groups (the "shadows" group, for
  one, holds the screen shadow mask, which must never be left out).

### Proposed

1. **Substitute** (`VICTORY_SUBSTITUTE=<hash>=<hash>`): in `pipeline.rs`'s `hand_out`, build the
   host pipeline (`make::Pending::new`) with the replacement shader taken from the shader table
   (the title creates both pipelines at load, so both containers are known); the title-facing
   pipeline and the book keep the original. Check first that both programs read the same root
   signature (`native::RootParam` layouts equal), else refuse. For: motion blur off (composite),
   depth of field off (temporal resolve).
2. **Neutral fill** (`VICTORY_FILL=<hash>=<value>`): in the dispatch path, when a pipeline is
   listed, clear each unordered view bound for writing (`ClearUnorderedAccessViewFloat`) instead
   of dispatching. Needs the views the dispatch binds, which the draw path resolves already
   (`draw.rs`); one clear per output per frame. For: ambient occlusion, volumetric gathers, bloom.
3. **Passthrough copy**: for a screen pass, copy the texture its pixel program samples first to
   its render target (same size and format family; else refuse and draw). For: lens distortion.
4. **Far cascade culling** for a "low shadows" level: drop cascade draws whose viewport lies in
   the atlas region of the last cascades (regions to be read from a capture).

Each one is a draw-path change of some size; none is worth starting before the A/B runs have
shown which effects cost enough to be worth a setting.

## Rendering at reduced resolution

Not feasible as a general mechanism:

- compute passes (most of the expensive ones: volumetric gathers, shadow tiles, ambient
  occlusion, temporal resolves) dispatch over pixel coordinates the title computes from its own
  constants; a smaller output needs a smaller dispatch and different constants inside the title's
  buffers;
- most consumers **load** texels by integer coordinates rather than sampling (the traits show
  loads in nearly every compute pass: 16 in the volumetric reconstruction, 20 in the temporal
  resolve), so a smaller texture read with full-size coordinates returns the wrong texels or
  nothing;
- the targets are the title's (sizes fixed at creation, aliased in its heaps); resizing one means
  a host-side twin, a viewport change and an upsample before every reader.

It could only work for raster passes whose every reader samples with normalised coordinates, and
those (the bloom chain) already run on small mips. The levers that do lower the resolution are
the title's own: the console profile (Series S picks smaller buffers for several of these
passes) and the render scale with DLSS.

## Verification plan

For the main session, with the PC free (no cargo, no agents, no other game; three runs or more
per configuration; the memory reaper would end unattended runs, so stay at the PC).

1. Build this branch's diagnostics runtime: `cargo build --profile diag -p victory --features diagnostics --locked`,
   and the launcher: `cd launcher; cargo build --release`. Every run goes through the launcher
   (`ProjectAlpha.exe --play --wait --report --experiment <config> --exe <diag victory.exe> --set ...`,
   launcher/README.md): its saved settings start the game, the run lands in its history and its
   session report reaches the server tagged with the configuration (admin: Experimentos A/B,
   against `fx-base`; tagged sessions stay out of the community numbers). `-NoReport` sends none.
2. List the configurations: `.\scripts\effects-ab.ps1 -List` (and `-List -Live`); `-DryRun`
   prints every run's launcher command line and starts nothing.
3. Cost first, in one scene per effect (live A/B; no run-to-run noise):
   `.\scripts\effects-ab.ps1 -Title <game folder> -Live -PhaseSeconds 20 -WorldSeconds 240 -Only fx-sunshadow-off,fx-volgather-off,fx-farshadow-off,fx-rtshadow-off,fx-mirror-off,fx-bloom-off,fx-ao-off,fx-heathaze-all`
   The summary's "live drawn ms" against "live left out ms" is the effect's cost.
4. Picture and stability, separate runs, interleaved, three each:
   `.\scripts\effects-ab.ps1 -Title <game folder> -Repeats 3 -Only fx-base,fx-heathaze-all,fx-glare-off,fx-volbeams-off,fx-sunshadow-off,fx-farshadow-off,fx-rtshadow-off,fx-waterlight-off`
   then the probes (expected to break the picture: they show what a fill or passthrough must
   stand in for): `-Only fx-base,fx-motionblur-off,fx-lens-off,fx-bloom-off,fx-ao-off,fx-volgather-off,fx-ssr-off,fx-grass-off`.
5. Compare: `out\effects-ab-<stamp>\summary.md` (fps against fx-base, p95, card memory at its
   highest, draws left out per frame: it must rise over fx-base, or the set matched nothing);
   pictures `out\effects-ab-<stamp>\<config>-<n>\shots\world+<frames>.png` are the same frame of
   the opening scene in every run: put each configuration beside fx-base at the same number.
   Judge stale outputs on frames where the camera moves.
6. Write down per effect: cost in ms, what the picture lost, anything stale or broken; then pick
   the F1 panel's first effects (skip-safe ones), and which of the proposed mechanisms is worth
   building for the rest.
