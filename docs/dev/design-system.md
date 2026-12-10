# Design system

One look for Togeda everywhere: the web app (`web/src`) and the native Mac editor in Rust and GPUI (`crates/app`).
These are Leo's rules (2026-10-27 to 2026-12-04, CLAUDE.md "UI rules"); this page is the short form every screen
follows, and `node .github/ds-check.mjs` (run in CI's `changes` job) fails a change that leaves it.

## Where the values live

| | Web | Native editor (GPUI) |
| --- | --- | --- |
| Tokens | `design/tokens.json`, written into `web/src/theme.css` (`@theme`), read by code through `palette.ts` | `crates/app/src/kit/theme.rs`, one for one with theme.css |
| Controls | `web/src/ui/kit.tsx` (Push, Tool, ToolToggle, Seg, Select, Checkbox, Radio, Sheet, menus, Avatar) and `ui/Icon.tsx` | `crates/app/src/kit/` (Push, Tool, Seg, Select, Checkbox, Menu, TextField, ListRow, GroupRow, sheet, knob, meter, M/S toggles) |
| Track colors | `--color-track-*` | `project::PALETTE` (re-exported as `theme::TRACK`) |

`design/tokens.json` is the source: the only place a token's value is written. Primitives are its raw values; the
names are semantic (what a value is for). `node design/tokens.mjs` writes the
token block of theme.css and of theme.rs from it (between the `tokens.json: begin` and `end` lines); the check fails
when either block was edited by hand, and still compares every color, size, corner and height of the two.

Colors are written in OKLCH (`oklch(L% C H)`, Leo 2026-12-03, "do recs" on the OKLCH and P3 page): lightness, chroma
and hue read as what you see, so a lighter or calmer step is one number. `design/oklch.mjs` turns each into the sRGB
hex that theme.css, theme.rs and the checks use (the same 8-bit colors as before); a color outside sRGB is refused.
The Mac app's windows are color-managed in Display P3 (`theme::p3_window`, GPUI's `use_display_p3`): every color is
converted to its exact P3 numbers when drawn, so it looks the same as before, and picture frames (video, cut lists,
code pictures) are decoded or drawn in P3 too. A few tokens are wide: `{ "oklch": <sRGB>, "p3": <wider> }` (Level,
Danger, Fade lime); they show the wider color in a P3 window on a P3 screen and the sRGB one everywhere else (the web,
offscreen shots, Linux). Keep wide colors for signals that should glow; track colors, the accent and warning stay sRGB.

## The rules

1. **Tokens only.** No color, size, corner or shadow written as a number in a screen. Web: Tailwind utilities from
   the theme (`bg-fill-2`, `text-fg-2`, `h-ctl`, `rounded-2`) or `var(--color-…)`. GPUI: `theme::c(theme::FILL_2)`,
   `px(theme::H_CTL)`, `px(theme::T_SM)`, and spacing as `theme::sp(steps)` (Tailwind's 4 px step: `sp(2.)` is the
   web's `p-2`, 8 px). Spacing stays on the 2 px grid: Tailwind steps on the web (`p-1.5`, `gap-px` for a 1 px
   hairline), never `p-[6px]`; `sp()` in steps of 0.5 (Leo 2026-12-01). A size used in one place (the picture
   track's 104 px) is a number there, not a token. Raw `px(…)` numbers belong only inside `kit/`, where the controls are drawn.
2. **Controls from the kit.** A screen builds with the kit's controls; a control the kit lacks is added to the kit
   (both kits when it exists on both), never drawn inline in a screen. No native browser controls (`<select>`,
   visible checkboxes or radios, `<progress>`), no browser right-click menu. Right-click menus are the kit's `Menu`
   in every build too, with the keyboard (Leo 2026-12-05, "make right clicks menu ours too"; they were NSMenus).
3. **Hard and soft surfaces, few colors** (Leo 2026-12-01). Hard surfaces are solid: `page`, `float` (menus,
   pop-ups, sheets) and `edge` (black lines). Everything in the flow is soft, white at an opacity over what it sits
   on: `fill-2` to `fill-4` (8, 12, 20 %), `sunk` (black 20 %), text `fg`, `fg-2`, `fg-3` (88, 60, 36 %). So a part
   one level deeper comes out a step lighter by itself. Two greys hold a screen together (Leo 2026-12-04, grey option 7,
   "two greys: frame and work"): the **frame** is `fill-2` (the browser, toolbar, track headers, ruler, the mixer) and
   the **work** is fill-2 twice (`fill-2-twice-solid`, and `well` the same: slots, the waveform well, the clip
   editor). There is no `fill-1` any more: it was a third grey for the browser and the ruler. A part drawn over other content (the canvas, absolute or
   pinned rows, GPUI painting) uses the solid twins (`fill-2-solid` …): soft there would let what's under it through.
   Blue (`accent`) means on or selected, nothing else. `level` (green) for meters, `warning` (amber) for problems and
   the squash meter, `danger` (red) for problems and End/Leave/Stop Hosting on Session. A track's color on its own
   things; people take the track colors by their color index (no palette of their own). Leo's track palette stays:
   Apple's system colors were rejected. Every track color carries the same dark label (the page color) at 4.5:1 or
   better: indigo velvet and amethyst, which needed white text, are retired slots that show as medium slate blue
   (Leo 2026-12-01). A new track color must pass that too.
4. **Square and compact, like Ableton Live.** Corners 1 px for small parts (20 px tall and under) and 2 px for
   controls, menus, sheets, cards and clips; round only avatars, dots and radios (`theme::round(d)` in GPUI). Control
   heights from the tokens, compact as in Live (Leo 2026-12-03, "shrink inputs like live"): `ctl` 20 (fields, buttons,
   pickers, segments; a segment's items 2 px in), `ctl-sm` 16, `ctl-xs` 14; bars 40; toolbar 52; ruler 36; timeline
   rows 64. Controls' words are 11, small ones 10.
5. **Type.** One font: Inter on every system (Leo 2026-12-02, "i like chromium inter best", replacing SF Pro
   Display), bundled with the app and the web. The web's `--font-sans` and the native `theme::font_family()` pick the
   same; never name another font. The app has four sizes (Leo 2026-12-04, "text size a)"): `T_NANO` 8 for a name
   inside a piano-roll note, the strips' In/Out (board pin 140, "go t2"; the browser's lists tried 8 and went back to 10 the same day, Leo "way to small"), `T_MICRO` 10 for small words, `T_XS` 11 for everything else (the project name in the toolbar too, board pin 141), `T_BASE` 13 for titles and the
   big displays; 12, 15 and 22 (`T_SM`, `T_TITLE`, `T_DISPLAY`) are the web pages' only. Line height 1.35 (GPUI's own
   default, 1.618, is too loose: the root sets `theme::LEADING`). One weight (Leo 2026-12-04, "no bold", "add weight
   only with color"): Regular (400) everywhere, the app and the web pages; emphasis is a color step (`fg-2` → `fg`),
   never Medium or Bold. Numbers (Leo 2026-12-03, "use tabular numbers, do apple
   tricks for fonts and numbers"): every text has Inter's tabular digits (`tnum`, `theme::features()`), so a changing
   or stacked number (counter, dB, pan, BPM, track numbers, counts, times) never shifts; a window root sets them with
   `.ui_type()` (family and features) and painted text with `theme::ui_font()`, never its own `font_family` or
   `font_features`. A number's sign is the true minus (−, U+2212, as wide as + and the digits), never a hyphen:
   `editor_core::typo::signed` / `minus`, never format's `{:+}`.
6. **Lines.** Every line is 1 pt (Leo 2026-12-04, "everything 1pt") except grid lines, which are hairlines (one device
   pixel; Leo 2026-12-04, "lines can be hairline"), in a line token, drawn through `kit::line`
   (screens never paint a line or a border color of their own; `kit::groove` is gone, it was the old name):
   - **edge** (`line-edge`; `line::edge_h`, `line::edges()`, `edge_color()`): between regions, the toolbar's foot, the
     Detail View's top (a one-device-pixel hair on its solid side). Not where two fills already part (the browser and
     the headers, the overview's corner, the arrangement's headers and lanes).
   - **groove** (`line-dark` over `line-light`; `line::h`, `line::edge(side)`): dividers inside a panel and between
     track rows; across it is a dark half point over a light half point, down (`line::v`) the dark alone, stopping
     short of the lines across it so every crossing is one color (Leo 2026-12-03, pick 3 of the crossing options).
   - **grid** (`line-grid-bar`, `line-grid`, `line-grid-well`; `line::grid_v/h(Grid::Bar|Beat|Well)`): bar lines, beat and row lines in the
     timeline, the roll and the Clip View, in the hairline before the place they mark; the ruler's ticks (`line::tick_v`),
     loop notches and the insert line take that same slot, so they sit on the grid line, never beside it.
   - **outline** (`line-outline`; `line::outline()`): only a field inside a well. Controls have no outlines (Live):
     only focus (the accent ring), a warning (`warning`) and danger keep an edge.
   - **marks**: the playhead (white), insert line and drop marks (the accent), and icons (`svg.icon.stroke`).
   The well is the work grey (rule 3) in every theme. No line where nothing differs on its two sides (under Main
   over empty space). ds-check fails 2 pt borders, other border colors, black at an opacity and device-pixel lines
   outside the kit; a fill that is not a line says why with `ds-ok`. The lab's Lines page shows each role.
7. **Full text, nothing on hover only.** Labels show their whole text; long names wrap to two lines between words
   instead of "…" and a tooltip. Tooltips may exist as extras; the info bar says what is under the pointer.
   Except a name the person typed, set into a fixed layout (Leo 2026-12-03, "do not change panel bc of text cut
   text"): a track or plug-in name in a header, a name inside a button or a box's words stay on one line and end in "…"
   (`glyph::ellipsize`, `Push::shrink`, GPUI's `truncate()`), as Live, Bitwig and Logic do, so a long name never
   moves chips, buttons or rows; the info bar names it whole.
   **Truncation rules** (Leo 2026-12-07, a Bank preset on a card knob read "…om The Next Ro…"): words never show cut
   at a box's edge or run under the next box. One line of words that may not fit says which kind it is
   (`glyph::Fit` on a div, the `glyph` functions in painters):
   - a name (track, clip, plug-in, preset, parameter, a choice a knob shows, section, person) keeps its start and
     ends in "…": `name_line` / `name_lines(2)`, `ellipsize`. Centered words too (GPUI cuts, then centers);
   - a file or folder keeps its start and its end (take number, extension): `path_line`, `ellipsize_middle`;
   - a number never loses digits (`value_line`, `fit_value`, `glyph::line`): its box makes room; where it can't,
     the unit goes first ("−12.5"), then decimals, then thousands ("125k"); a count drops its word ("52");
   - the app's own words get their room or wrap between words (above);
   - a box shared along a row (section pills) ends where the next starts; a name with no letter left shows none.
   The full text is in the info bar. `shots`' `looks` names any cut words (`targets::cut_words`, from the letters
   drawn: one shown in part at its box's edge or under a later fill on its line; scrolled lists, the window's edge
   and pop-ups excepted), so `looks.test` and `truncation.test` fail on them.
8. **Session View is one panel** (Leo 2026-12-04, pins 84, 92, 105-107, 111-125): no page between the browser, the
   tracks, the spare room, the returns and Main. The empty slot grid fills from the last track to the returns, down
   the scene rows only, with hairlines at its two edges in the tracks' divider color; below the scenes it is plain.
   Strips are 80 pt and touch, square, with a hairline only between two strips of one box. "+ Track", "+ Return" are
   heads like a track's; Add Scene is a drawn +. Slot rows part with one dark hair. A return's strip has an Output.
   Up to 4 returns show in the sends box, 4 to a row.

9. **Words.** Main (never Master) for the main output, project (never song) for what you open and share, the app is
   Togeda (never Togeda Bridge), Output and Input for routing, US spelling (Color, Quantize, canceled), Mac key
   names (Cmd, Option, Shift, Control). Session's Live and Intervals modes on the Session app.
10. **Shadows.** Two: `pop` (menus, pop-ups) and `sheet`; a chosen segment has none, it is lighter. GPUI:
   `theme::shadow_pop()` and `shadow_sheet()`, never GPUI's `shadow_lg()` presets.
11. **One for one.** A GPUI screen ported from the web keeps the web's sizes, words and order; where it differs on
    purpose, a comment says why. The two editors are checked side by side when a screen lands.

12. **Roles, not numbers** (Leo 2026-12-04, "do all" on the semantic tokens page FPWDE3g9kL5Rk13hnSvcwY). Tokens come
    in three layers: seeds (OKLCH seeds per theme, the type scale, the 2 px grid), roles (what a value is for) and parts
    (one control's sizes). Screens read roles and parts only:
    - **States and surfaces**: `hover`, `pressed`, `row-hover`, `zebra` (soft, per theme).
    - **Washes**: `accent-wash` (selected), `accent-pick` (can be picked or mapped, a picked key or chip),
      `accent-strong` (picked and held), `warning-wash`, `warning-mark`, `sel-wash`, `sel-edge`.
    - **Scrims and veils**: `scrim` (behind a sheet, outside the view or loop), `on-picture`, `halo` (under a
      mark), `veil` (over a muted clip).
    - **Meter zones**: `meter`, `meter-clip`.
    - **Opacities** `theme::O_DISABLED`, `O_DIM`, `O_QUIET`, `O_HOVER`; never `.opacity(0.4)`.
    - **Text styles** `theme::TS_LABEL` (names, labels and values), `TS_CAPTION`, `TS_BODY` with
      `.text_style()` (size, weight and leading together); a line height is a style's `lead`.
    - **Spacing** `theme::SPACE_INLINE` 2, `TIGHT` 4, `GAP` 8, `SECTION` 16, `ROW_Y`, `PAD_PANEL`;
      the kit uses them, screens move to them as they are touched (`sp()` steps stay legal).
    - **Insets** (Leo 2026-12-04, margin system, "do it"): one per kind of box, written once in its kit container,
      `theme::INSET_SHEET` 16 (sheets, the Settings window), `INSET_PANEL` 10 (floating panels; side panels' head, tabs,
      Chat list and box), `INSET_POP` 8 (the Audio/MIDI menus, the plug-in picker, the pin card) and `INSET_CARD` 6 (a
      plug-in card's bars, across). Screens never pad those boxes; a title row takes back its own line height so its
      words sit as far from the top as the buttons from the bottom. ds-check fails other padding on the containers and
      an inset used outside its kind.
    - **Parts** `theme::P_*`: knobs (26, lg 32, box 28, col 56; a card's knob cell is its column less 2 px a side), icons (`theme::ICON` 16, `ICON_LG`
      20), panels (sm 240, 280, lg 340, sheet 440, sheet-lg 780), columns (label 64, label-lg 112, field 84, num 56) and
      the timeline's marks.
    - **Motion** `theme::M_FAST` 150 (a wait shows), `M_BASE` 250 (a launch blinks), `M_SLOW` 400 (a wait stays), `M_PULSE`
      1200 (an agent's edit, a wait's sweep), and **layers** `theme::Z_FLOAT` < `Z_POP` < `Z_SHEET` (deferred priority).
    - Trimmed the same day (Leo 2026-12-04, "do recs" on the trim list; O_HOVER and T_NANO stay in use): one state
      step for Push, three accent washes, three text styles, four motions, three layers, no unused parts. Add a role
      only when a screen needs it.
    - **Themes** (Leo 2026-12-04): a theme is seeds in tokens.json `themes` (mode, neutral hue and tint, page/float
      lightness, fill steps, text strengths, accent, selected time, track lightness and chroma, and optionally its own
      track `palette`); tokens.mjs derives every color per theme into theme.rs (`THEMES`, `Col::now`, `track_now`).
      One for now: Paper (light, warm, its own track palette; Leo 2026-12-05, "keep only paper theme for now"). The base
      tokens (Graphite's colors) stay the web's. The others' seeds are in tokens.json `theme-starts`, the starts of the
      Theme tuner (Settings › Theme › Custom and the lab); a removed theme's key reads as Paper. `TOGEDA_THEME` and shots
      `--theme` pick one. The app derives a custom theme itself (kit/theme_derive.rs, tokens.mjs's derivation in Rust,
      held to THEMES and to tokens.mjs by tests).
      Words on track colors are `LABEL`, on the accent `ON_ACCENT`, never PAGE or WHITE.
    - **Type and panels** (Leo 2026-12-04, "text size a)", "do recs"): the app's text is `T_NANO` 8 (inside a
      piano-roll note, In/Out, the browser), `T_MICRO` 10, `T_XS` 11 and `T_BASE` 13; `T_SM`, `T_TITLE` and `T_DISPLAY` are the web pages'
      only (ds-check). Panels sit on `P_PANEL_SM` 240, `P_PANEL` 280 (the browser and side panels), `P_PANEL_LG` 340 and
      `P_SHEET` 440; a floating panel measures its own height to stay on screen. A sheet is `P_PANEL_LG` 340 (a
      confirmation), `P_SHEET` 440 or `P_SHEET_LG` 780 (Export, Keyboard Shortcuts), never another width.
    - **Track color uses** per theme (`track-use`: waveform ink, selected step): `theme::track_ink()`, `track_picked()`.
    - **Hit size** (Leo 2026-12-04, "do recs" 5 of the gaps list): every mark is clickable over at least `hit` 16 pt
      (`theme::P_HIT`; `editor_core::hit::HIT`, half of it `REACH` 8) however small it's drawn, its zone centred on the
      mark: fade handles, the gain line, the loop brace and its ends, S/E flags, warp and tempo markers, the playhead
      triangle, automation points, note ends and stems, clip edges, the Detail View's edge, scroll bar thumbs (4 px
      drawn, 16 grabbed) and dividers. Zones never take a neighbour's press: the nearest mark wins (`hit::nearest`), a
      mark narrower than 3 zones gets a third of it (`reach_in`), and a widened zone gives way to a control or a clip
      it overlaps. The info bar names the mark in its widened zone too. app/hit_tests.rs presses 7 pt off each mark;
      a grab distance under `REACH` or a mark under 16 pt with no zone fails it.
    - **States** (Leo 2026-12-04, "do recs" 6): every kit control (Push, Tool, Seg, Tab, Select, Checkbox, Radio,
      TextField, Knob, Fader, ListRow, menu rows) shows rest, hover, pressed, focus (Tab only: the 1 px inset accent
      ring), disabled (`O_DISABLED`), selected or on, and mixed where a value can differ across a selection (an en
      dash in `mixed`; Checkbox and Radio an accent box with a dash). Every state draws from the state tokens only
      (`hover`, `pressed`, `row-hover`, `lit`, `row-picked`, `mixed`, `accent-pick`, the accent and the words on it),
      read from the contract in kit/states.rs (`states::look`), never a token of the control's own. Hover and
      pressed are veils over a control's own grey. Each control takes `shown(state)` to draw a state still. The lab's
      States page shows the grid in every theme; kit/states.rs's tests fail a missing state or one drawn outside it.
      Blue or grey (Leo 2026-12-05, "do recs" on the states audit, 9a): blue (the accent) is a switch that's on
      (Checkbox, Radio, Loop, Solo, Mono, a lit toggle); grey is the item you picked (a list row, a Seg or Tab, a Tool, a
      selected track or clip). Pressed is always a step past selected: a row being pressed takes `lit`, a step darker
      than `row-picked`. Main's Solo | Cue is a Seg, so it picks grey (7a).
    - **Painted boxes hover too** (Leo 2026-12-05, states audit 1a 2a 5a 8a): boxes a view paints itself (the track
      headers' value boxes and toggles, the mixer strips' boxes, knobs and faders, the roll's keys) take the same hover
      and pressed through kit/hot.rs: `hot::paint` or `hot::state` for a box, `hot::frame(owner)` before the owner
      paints, `hot::moved/down/up` from its mouse handlers. A held value stays pressed while its drag goes on.
    ds-check fails a color at a literal opacity, `.opacity(<number>)`, a literal line height, knob sizes, literal icon
    sizes, a kit control's literal duration and a literal deferred priority outside the kit. The lab shows each group
    (Colors, Text styles, Spacing, Parts, Opacity, motion and layers).

13. **The wheel only scrolls** (Leo 2026-12-04, "Values never change on the scroll wheel"). No volume, pan, knob, fader,
    field or value box changes on the scroll wheel anywhere: headers, strips, Session View, Clip View, cards. Values move by
    drag, keys or typing. `crates/app/scenarios/wheel-values.test` wheels over every header box and expects no change.
14. **Values are typed on double-click only** (Leo 2026-12-04, "typing into a value starts only on double-click"). A
    single click or a drag on a value does what it did (a drag changes it, a click selects or does nothing) and never
    opens a field; a double-click types it, with its whole value selected; only Option-click resets to the default
    (a double-click no longer does). One rule in the kit, `kit::value` (`types_on`, `types_on_click`, `value_press` /
    `ValuePress`), asked by every value: the toolbar's displays, track headers' and Session View strips' boxes, the
    info bar's selected time, the MIDI Mapping Browser's Min and Max, plug-in cards (Option-click resets; typing waits
    for the host's text-to-value), and every number field (`TextField::digits`: Clip View, piano roll, sheets), which
    a single click leaves alone. Names and search boxes are text and still type on a click.
    `crates/app/scenarios/dblclick-types.test` clicks the tempo and a volume box once (no field), then double-clicks.

## The lab

`lab` (docs/dev/native.md "Component lab") shows every token and kit control in all its states, in a window or as
pictures and words. A control added to the kit gets a page there (a test fails without one); check a kit change on its
page before and after. The States page draws every control in every state (`lab --shots DIR --page states --theme KEY` for
each theme).

## The check

`node .github/ds-check.mjs` reads the files (no build, about a second) and fails on:

- GPUI (`crates/app/src`): a `0xRRGGBB` color or `rgb(…)` outside `theme.rs`; `px(<number>)` outside `kit/`;
  `theme::sp()` off whole pixels; a font named anywhere but `theme::font_family()`; `.font_family(` or
  `.font_features(` outside theme.rs (roots use `.ui_type()`); a format's `{:+}` sign (also in crates/editor_core); a font weight other than NORMAL (the lab may show others); a corner that isn't `R1`, `R2` or
  `round()`; GPUI's presets (`rounded_md()`, `shadow_lg()`, `text_sm()`, `p_2()`, `gap_4()`); "Master",
  "Togeda Bridge" or British spellings in a string.
- Web (`web/src`, except the dev pages): Medium, Semibold or Bold; corners over 2 px (`rounded-lg`, `rounded-[4px]`,
  `border-radius: 4px`); a hex color in a class (`bg-[#123456]`) or in a string in .ts/.tsx; `<select>` or
  `<progress>`.
- Tokens: a token block in theme.css or theme.rs that differs from design/tokens.json, and any GPUI color, size,
  corner, height, person or track color that differs from theme.css; a track color the page's dark text reads on at
  under 4.5:1; a `KEPT` list in palette.ts or the project crate that differs from tokens.json's kept slots.

A line that has to break a rule says why on the same line with `ds-ok: <reason>` (a window's first size, a Google
logo's own colors), or on the line before with `ds-ok-next: <reason>` where a comment can't go. Keep these rare: a
second use of the same value is a token.

What the check can't see, a person checks on screenshots: spacing that reads differently from the web, truncated
text, wrong words in sentences, hover-only parts. Editor screenshots: `shots` and
`guide-shots` (docs/dev/native.md "Guide pictures").
