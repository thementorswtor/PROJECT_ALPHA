# Product

## Register

product

## Users

PC players, in Brazil and abroad, with no technical background. They own the console game and want to play it on their PC without stutter or crashes. They are at home, at their gaming PC, often with a controller in hand. The first time, they go through the first-run wizard; after that, they open the launcher and press PLAY.

## Product Purpose

The Project Alpha launcher reads the PC, picks stable settings and explains why, prepares everything the game needs (graphics files, shaders) and opens the game. Success means playing without stutter on the first try, and understanding what happened, in plain words, when something goes wrong.

## Brand Personality

Reliable, direct, game-native. It talks like a friend who knows PCs: no jargon, never alarming, one short reason per choice. The reference is a console game launcher (Xbox app, Steam Big Picture, Battle.net): the game's art leads, buttons are large, navigation is obvious. The look is a calm, dark desktop app in the family of VILauncher: flat surfaces, thin borders, one pink action.

## Anti-references

- SaaS dashboards: identical cards with icon, title and text; everything wrapped in a card.
- Glass on everything: blur, glossy highlights and floating translucent panels as decoration. (The launcher used an Apple "Liquid Glass" look up to 0.2.2; docs/liquid-glass-v2.md describes it and is superseded.)
- Grey driver control panels: dense, technical, joyless.
- Variables, logs and file paths in the average player's face (they belong behind an "advanced" door).

## Design Principles

1. The game's art and PLAY lead every screen that is about playing.
2. Explain the why in one sentence; details on demand.
3. One step at a time: the wizard shows only what this step needs, and nothing that skips ahead (no PLAY before the shaders are prepared).
4. Flat and calm: content sits on one dark surface; a card is a 1 px border and a hint of fill, used for things that belong together, not around everything. No gloss, no glow at rest.
5. Works with a controller and a keyboard, not only a mouse.

## Visual Language

The tokens live in `src/theme.rs`; new UI uses them instead of new colours or radii.

- **Frame.** A solid sidebar flush with the window's left edge (icons only below 1100 px wide), the selected item on a light fill with its icon in pink. Windows-style minimise and close in the top right corner. The content surface carries a band of the blurred art at the top that fades into it: tall on Jogar, short elsewhere.
- **Jogar.** A hero on the art band: the cover, the readiness chip and a short line, the game's name large, then PLAY with two square buttons beside it (game folder, settings) and one line on the current settings. Under it, tabs (Visão geral, Seu PC, Histórico) with a pink underline on the chosen one.
- **Colour.** Base `#17141b` (sidebar), surface `#201b25`, text near-white with muted and faint steps. One accent, pink `#e8479f`, for the primary action, the selected tab and the selected sidebar icon; green, amber and red only for state.
- **Shape.** Corners 8 for buttons, fields, chips and items inside a card; 12 for cards and popups. Buttons are rectangles with that corner, not capsules; only switches and sliders stay round.
- **Type.** Segoe UI Variable for text, Segoe UI Bold and Black for titles; page titles 28 px, the game's name on Jogar 50 px with tight tracking.
- **Steps and tabs.** The first-run wizard shows its steps as a tab strip: the current step bright with the pink underline, done steps with a green check, the rest faint.
- **Motion.** Short and quiet: hover lights a control, a press sinks it 2 %, pages and wizard steps fade in and rise 8 px, the tab underline slides. All of it off with Windows' animations off.

## Accessibility & Inclusion

- Respect Windows' "Show animations" setting: with it off, motion is reduced to instant state changes.
- Visible focus, and navigation by controller and keyboard.
- Text stays legible over the art band: the band darkens at the top and fades into the surface under the content.
