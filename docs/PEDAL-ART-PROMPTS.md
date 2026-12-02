# Pedal art prompts

Prompts for the character pedals (PLAN §8, pedal family). Two passes:

1. **Artwork:** Claude draws each pedal's illustration as an SVG (one
   theme per pedal, below).
2. **Integration:** Claude Design places the artwork on the pedal
   enclosures and the pedalboard in the GB-1 look.

Rules for every prompt: original characters only. No logos, mascots,
product names or likenesses of existing brands, films, games or
characters, and no imitation of a living artist's signature style. The
art must read at 120 px wide (a pedal on a phone) and at 360 px (desktop
detail view).

## Shared style brief

Paste this above each artwork prompt.

> You are illustrating a boutique guitar-pedal-style effect for a music
> app called CONFUstudio. Style: cartoony **stencil** art. Bold flat
> shapes cut as if from a spray stencil, with visible bridges in the
> letterforms and shapes, 2–4 flat inks plus the paper colour, a slight
> misregistration offset (2–3 px) on one ink, and a fine halftone or
> spray-grain texture on the largest fill. Thick confident outlines,
> exaggerated expressions, readable silhouette at thumbnail size. No
> gradients beyond the halftone, no photo textures, no text other than
> the pedal name when asked.
>
> Deliver: one SVG, viewBox `0 0 360 240` (landscape art panel), inks as
> CSS custom properties on the root (`--ink-1`, `--ink-2`, `--ink-3`,
> `--paper`) so the app can recolour it per track, grouped layers
> (`#bg`, `#character`, `#fx`, `#title`), no embedded raster images, under
> 40 KB. Also deliver a 120 × 80 simplified variant (`#mini`) that keeps
> only the silhouette and one prop.

## Artwork prompts (one theme per pedal)

### Partizan — compressor

> **Theme: constructivist propaganda poster.** A stern partisan heron in
> a peaked cap and greatcoat stands on a rooftop, one wing raised flat
> like a palm pressing down an unruly sound wave that bulges up from
> below; the wave is squashed into a tidy, level line under the wing.
> Diagonal composition at 30°, a big rising-sun burst of rays behind,
> a five-pointed star badge on the cap. Inks: signal red `#c8102e`, ink
> black, ochre `#d9a441`, paper cream `#efe6d2`. Blocky slab title
> "PARTIZAN" set along the diagonal with stencil bridges. Mood: dry
> humour, "order is restored". Second pose for the Iron regime: the
> heron clenches a fist and the wave is a flat iron bar.

### RonaldDuck — side-chain ducker

> **Theme: 8-bit and 16-bit retro arcade.** A cheerful pixel-art duck in
> a sailor cap ducks under a wave each beat. Draw a four-frame strip
> (stand, crouch, lowest, spring back) on a scrolling pixel-water
> horizon, like a side-scrolling platformer level, with a score counter
> in pixel digits and a "×4" beat multiplier. Pixel grid of 4 px, a
> 16-colour palette limited to: duck yellow `#f6c945`, beak orange
> `#f07a28`, deep sea blue `#1d3c78`, foam white, black outline. Keep the
> stencil feel by using solid pixel clusters, no anti-aliasing. Title
> "RONALDDUCK" in a chunky pixel font. The crouch frame is the cover
> pose; the four frames are also delivered as separate `<g>` so the app
> can animate them with the duck curve.

### Fabulous EQ — parametric EQ

> **Theme: 1960s space-age retrofuturism, googie and glamour.** A
> fabulous diva robot with a bouffant made of antenna loops and a
> feather boa that *is* the EQ curve: the boa rises and dips across the
> panel in smooth bells, a shelf at each end. Boomerang shapes, starbursts,
> a kidney-shaped chrome mirror, orbit rings. Inks: atomic teal `#2bb3a3`,
> flamingo pink `#f28aa8`, chrome grey `#9aa3ad`, midnight `#1b1f3b`,
> paper `#f4efe4`. Title "FABULOUS EQ" in an upright space-age script
> with stencil bridges. The boa curve is a separate path (`#curve`) so
> the app can redraw it from the real EQ bands.

### BadDog — overdrive

> **Theme: Japanese manga stencil, delinquent-gang ("bad boy") look.** A
> scruffy green-coated bulldog with a pompadour, a toothpick, a sticking
> plaster on the nose and a long school jacket worn like a cape, arms
> crossed, leaning on a speaker cabinet. Manga speed lines and a
> screen-tone background, an impact star behind the head, a sweat-drop
> and a "grr" growl lettered as a sound effect shape (no real words).
> Inks: overdrive green `#3f8f4a`, warm mid-tone cream, jet black, a
> single hot accent of tangerine `#ff7a1a` for the eyes and the
> toothpick tip. Title "BADDOG" in heavy brush-cut stencil letters.
> Mood: loud but loyal, warm grit rather than menace.

### BatCat — distortion

> **Theme: Silver-age comic-book halftone noir.** A sleek black alley
> cat wearing a generic bat-eared domino mask and a short cape crouches
> on a rooftop gargoyle against a huge full moon; city skyline
> silhouettes below, a searchlight beam that has a cat-head shape cut
> into it. Big Ben-Day dots on the sky, hard diagonal shadow cuts, a
> jagged "KRZZT" style impact burst for the distortion (abstract
> shape, no onomatopoeia text). Inks: night violet `#2a1f4f`, moon
> yellow `#f2d45c`, alarm red `#d7263d`, black, paper. Title "BATCAT"
> in bold slanted comic block letters. The mask must be a plain,
> original design: no emblem, no logo shape, no costume of any
> existing hero.

### FireFighter — limiter

> **Theme: Shōwa-era retro tin toy and matchbox label.** A wind-up tin
> fire-engine robot with a ladder on its back, a brass helmet, and a
> hose that sprays a wall of water to hold a fire back behind a ruler-
> straight line (the ceiling). Printed-tin look: flat lithographic
> colours, tab-and-slot seams drawn as lines, a wind-up key on the side,
> a small round enamel badge with a flame inside a shield. Inks: fire-
> engine red `#d62828`, brass `#c9a227`, sky blue `#4ea5d9`, black,
> paper `#f3ead8`. Title "FIREFIGHTER" in a rounded label-style face
> with stencil bridges.

### Marsattack — echo

> **Theme: 1950s pulp sci-fi poster.** A flying saucer with a bubble
> dome hovers over a desert ridge, firing a ray that splits into
> repeating rings that shrink and fade into the distance: each ring is
> an echo repeat. A big-brained, bug-eyed martian waves from the dome;
> the ground shows a tiny tape reel left behind as a crater. Pulp-
> poster inks: radioactive green `#7bc950`, saucer silver, sunset orange
> `#f08a24`, deep space purple `#2b1640`, paper. Title "MARSATTACK" in
> a wobbly, wide pulp-movie headline face. The rings are a separate
> group (`#repeats`) so the app can space them by the delay time.

## Claude Design prompts (integration)

Attach the CONFUstudio design system and the SVGs above.

### 1. One pedal enclosure, all variants

> Design the **effect pedal enclosure** for the CONFUstudio GB-1 effects
> rack, as a component with one variant per pedal: Partizan, RonaldDuck,
> Fabulous EQ, BadDog, BatCat, FireFighter, Marsattack, plus the plain
> house effects (Delay, Reverb, Punch).
>
> The enclosure belongs to the GB-1 hardware: a die-cast box with
> rounded corners, the cream-grey body and screws of the main device,
> soft top light and a short drop shadow. From top to bottom:
> - input and output jack sockets on the side edges;
> - the name plate and a small slot number (#1, #2…), with grip and
>   remove controls kept in the existing positions;
> - the **art panel** (the pedal's SVG, 3:2), set into the enclosure like
>   a printed metal plate with a thin bevel; the plain effects get a
>   quiet engraved icon instead;
> - four knobs in a row, using the existing knob component, each with a
>   short caption and its value;
> - a function strip for pedals that have one: Partizan's gain-reduction
>   lamps, RonaldDuck's curve screen with three handles and the Trigger
>   picker, Fabulous EQ's band screen, Marsattack's repeat rings;
> - the footswitch with its LED and ON / BYPASSED label.
>
> Bypassed: the art desaturates to 40% and the LED goes dark; nothing
> else moves. Show the variants side by side at 320 px wide (desktop
> rack) and 160 px wide (phone drawer), light and dark rack. Keep the
> art's inks, but let one ink pick up the track's colour (`--ink-1`)
> when the pedal sits on a track.

### 2. The pedalboard

> Design the **pedalboard view** that holds these pedals: a vertical
> board between "Instrument out" and "To mixer" jacks, pedals connected
> by short patch cables drawn as rounded black cords, an "Add effect"
> slot at the end with the dashed outline of an empty pedal. Show a
> track board (three pedals), a group board, and the master board with
> FireFighter fixed last. Include the drag-to-reorder state (a lifted
> pedal with a deeper shadow and the gap opening) and the effect picker
> listing the pedals as small cards with their `#mini` art.

### 3. The pedal family sheet

> Make a one-page **family sheet** for the pedal line: all seven pedals
> in a row on a workbench surface, each with its name, effect type and
> a one-line character tagline (Partizan "order is restored",
> RonaldDuck "duck on the beat", Fabulous EQ "every band a diva",
> BadDog "warm grit, loyal bite", BatCat "fuzz from the rooftops",
> FireFighter "nothing gets past the line", Marsattack "repeats from
> outer space"). Use it to check that the seven themes feel like one
> family: same enclosure, same stencil texture, different worlds.
