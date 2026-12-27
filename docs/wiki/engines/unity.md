# Unity

[Engine Wiki](../README.md) · Adapter ID: `unity`

## Game status

| Game or project | Status and evidence | What the test reached |
| --- | --- | --- |
| AI Shoujo | Menu | Accepted the default world name and selected the first character. The player picker showed nine cards. A large library caused multi-minute pauses. World entry remains unverified. |
| Emotion Creators | Menu | The editor showed character cards. Loading a preset changed the current name. The 3D preview was missing with program draws both enabled and disabled. |
| Koikatsu Sunshine | Rendered | Captured the player at 1,100 frames. Progress beyond that capture is unverified. |
| Room Girl | Blocked | The recorded IL2CPP startup stopped during managed initialization before the title. |
| Summer Vacation Scramble | Startup | The Windows x64 guest ran the first eight frames and drew the loading overlay in a muted, headless run. Title input and gameplay remain unverified. |
| [Custom Order Maid 3D 2](https://vndb.org/v26900) | Separate adapter | Use the [dedicated adapter](com3d2.md) for the tested release. Generic Unity playback is unverified. |

## Which file do I open?

Select the game's `.exe` if the folder also contains Studio or a second
Unity player. Keep the matching `<name>_Data` directory next to it. The
detector distinguishes Mono via `Managed/Assembly-CSharp.dll` and IL2CPP
via `GameAssembly.dll` plus `il2cpp_data/Metadata/global-metadata.dat`.

```sh
./target/release/crysirror play "/path/to/Game.exe" --detect-only
```

## Does a bound Unity API mean it works in the game?

No. The Windows Mono 2018.2.21f1 audit
found a dispatch binding for all 6,449 audited internal calls. That audit
did not launch a game or establish handler parity. The separate bootstrap
and rendering tests cover named titles and scenes. Check the report for
your game and backend before treating an API or feature as verified.

The installed Mono cross-version audit
also records the exact 2017.4 Emotion Creators and 2019.4 Koikatsu Sunshine
manifests and the behavior checked for new bindings.

## Early standalone Mono

The three examined Mac frameworks have a binding candidate for every
internal call. Unity 1.2.2 declares 694, 1.6.1 declares 929 and 1.6.2
declares 925. The [Unity harness](../../../crates/crysirror-unity/README.md)
exercises selected behaviors through the original DLLs, including animation,
texture frames, camera clears and sampled border pixels. Authored scenes
also boot on 2.0.0, 2.1.0, 2.5.1 and 2.6.1.

The [Unity 2–4 checks](../../validation/unity-2-4-mono-2026-12-24.md)
cover 17 specific Mono frameworks. Their 36,505 internal-call declarations
all have binding candidates. Selected behavior tests include terrain height
edits, Animator parameters, callback dispatch and camera clears.

## Unity 5 standalone Mono

The [Win64 binding and behavior checks](../../validation/unity-early-mono-2026-12-24.md)
count declarations by module, MVID and MethodDef for each player. A
candidate has a handler. The unavailable column covers Android JNI
methods absent from the standalone registration tables. CrySirror raises
a managed exception for those methods. Hardware and player-specific
limitations are listed below.

| Framework | Declarations | Candidates | Unbound | Unavailable |
| --- | ---: | ---: | ---: | ---: |
| 5.0.4f1 | 3,392 | 3,392 | 0 | 0 |
| 5.1.5f1 | 3,542 | 3,542 | 0 | 0 |
| 5.2.5f1 | 3,790 | 3,790 | 0 | 0 |
| 5.3.8f2 | 4,325 | 4,179 | 0 | 146 |
| 5.4.6f3 | 4,541 | 4,395 | 0 | 146 |
| 5.5.6f1 | 4,991 | 4,845 | 0 | 146 |
| 5.6.2f1 | 5,466 | 5,320 | 0 | 146 |
| 5.6.7f1 | 5,471 | 5,325 | 0 | 146 |

The [framework tests](../../../crates/crysirror-unity/src/native/bind/early_objects_tests.rs)
exercise clip and mixer graph state, 2D forces, billboard material blocks,
local service settings, terrain emission and instance submission where
available. The [startup harness](../../../crates/crysirror-unity/src/player_legacy3_tests.rs)
uses authored scenes. All eight profiles reached the world upload with
the built-in cube. Final pixels and commercial game progression remain unverified.

## Known gaps

- Commercial game playback on the early standalone path remains unverified.
  GooLattice deformation, full joint simulation, fixed-function shader
  combinations and synchronous HTTP remain incomplete. The five GooBall
  calls require an authorized publisher service for live operation.
- Early terrain LOD transitions, cloth tearing and shader execution remain
  incomplete. Unity 2.0 curve editing and signed cache authorization require
  trusted host verification.
- Unity 5.1–5.3 cloud tests use isolated storage and controlled HTTP
  replies. Compatibility with live analytics servers remains unverified.
  The Windows player has no mobile ad delivery or active VR device.
- Unity 5.2–5.6 render events support live managed callbacks with the
  expected signature. Mesh views expose guest copies of software buffer
  data. Native graphics plug-ins, writable GPU mappings and compute shader
  execution remain outside that path.
- Unity 5 UNet supports in-process loopback. Terrain emission uses a
  single-bounce approximation. Legacy Director tests cover seek, state,
  frame preparation and stop. Complex playback graphs, per-instance
  properties, shadows, joint constraints and particle shaders need further work.
- The early standalone path requires a matching framework and embedded type trees. Web Player archives and editor projects do not boot through that path.
- Desktop Unity 1.0 and iPhone 1.0 each lack an original test assembly.
  Mono module inventories do not establish CoreCLR or IL2CPP support.
- The experimental Windows x64 IL2CPP path requires the Unity crate's
  `il2cpp-guest` feature and `CRYSIRROR_IL2CPP_GUEST=1`. It reads the installed
  `GameAssembly.dll` in guest memory. It does not load arbitrary host DLLs.
  Script deserialization reuses instance field offsets within a player,
  keyed by the concrete guest class. Field values and GC writes remain
  per object. Closed generic signatures, Burst AOT plug-ins and serialized managed
  reference registries remain incomplete.
- The x64 guest JIT on macOS and Linux can reuse relocatable Cranelift
  output across processes. It still reads the original player files, lifts
  guest instructions and resolves the current process's addresses. Each
  GameAssembly image has a separate authenticated pack of up to 256 MiB
  under the user's CrySirror cache. A busy or inaccessible pack leaves the
  JIT running without persistence. Set `CRYSIRROR_GUEST_CACHE=0` to disable
  persistence or give an absolute private directory for testing. Set
  `CRYSIRROR_GUEST_CACHE_REPORT=1` to log hits, misses and rejected records.
  [The comparison harness](../../../crates/crysirror-unity/tools/test_guest_cache.py)
  measures startup and compares the last frame across five launches using
  fresh save directories. With eight frames, both tail percentiles are
  the slowest startup frame. To compare builds, add `--baseline /path/to/old/crysirror`.
  The harness primes a separate cache per build and measures four warm runs
  in baseline, candidate, candidate, baseline order. `metrics.json` includes
  the slowest frame and every frame taking at least 250 ms.
  The x64 guest samples frequently dispatched loops and compiles directly
  connected blocks together at VM exits. Set `CRYSIRROR_GUEST_HOT_LOOPS=0`
  to compare single-block dispatch with the same executable and cache.
  `CRYSIRROR_GUEST_MEMORY_REPORT=1` also reports the number of joined entries.
- `Shader.Find` checks live shader names before the player catalog and built-in
  files. It indexes serialized names in file order and retries unresolved type
  trees. Missing post-processing programs can still leave passes undrawn.
- IMGUI windows use the managed `GUI.CallWindowDelegate` for per-window
  layout and skin changes. The [two-window harness](../../../crates/crysirror-unity/tests/fixtures/GuiWindow.cs)
  checks callback order, clipping offsets, control sizes and mouse capture
  on the three 2017.4–2019.4 Mono samples, 2023.2.22f1 and 6000.0–6000.7.
  The 2023 and Unity 6 tests use the 2019.4.9f1 core library with their
  original Unity modules. In 6000.7, the player uses EventIMGUIBindings
  for event selection and the zero-argument EndGUI for layout.
  The Windows IL2CPP check covers delegate identity, without exercising
  a complete window. Window stacking and drag behavior remain incomplete.
- The built-in camera path collects UI Toolkit intermediate renderers,
  copies registration data, filters world-space nodes by layer, scene and
  frustum, and dispatches add, execute and cleanup callbacks. The
  [camera harness](../../../crates/crysirror-unity/tests/fixtures/CameraUIR2021.cs)
  checks geometry, callback order and recovery after a managed exception.
  The Windows x64 IL2CPP 2021.3.33f1 check covers argument transfer only.
  Shadow passes are unsupported. Custom render pipelines and full-game
  world-space panels have not been verified.
- In the tested Linux Mono 6000.0–6000.7 builds, `CanvasRenderer.GetMesh`
  returns a separate view of the submitted geometry. Repeated reads reuse
  the same view until replacement or clearing. The canvas harness checks
  the original managed calls, view lifetime and clipped draw packet.
- Linux Mono 6000.6 and 6000.7 expose the combined mesh's entity ID through
  `Renderer.staticBatchIndex` while a MeshRenderer has a live MeshFilter
  mesh and a nonempty static batch range.
- Linux Mono 6000.2–6000.7 supports procedural triangle mesh LOD ranges and
  selection curves through Mesh and MeshData, including read-only snapshots,
  writable copies, application and disposal. Renderer.forceMeshLod selects
  a level for scene and translated shader draws. Desktop pixel tests cover
  scene geometry. Automatic screen-relative selection and imported level
  tables are missing from this path. Shader-path pixels remain unverified.
- On Linux Mono, Unity 6000.6 and 6000.7 can read the name, description,
  flags, type, four default components and texture dimension together from a
  ShaderLab property. In 6000.7, material and global change tracking expose
  separate property and keyword lists. Reading one clears only that list.
  The tracking switch controls future writes and preserves pending entries.
  Integer material and global shader parameters keep their signed 32-bit
  values through constant upload. Custom GPU programs and all command-buffer
  side effects are outside the scope of these checks.
- `Shader.FindTextureStack` reads ShaderLab texture attributes, including
  explicit layer indices. The material test invokes the original public
  method against authored properties on Linux Mono 2023.1.22f1, 2023.2.22f1
  and eight 6000.0–6000.7 builds. The 2021.3.33f1 Windows x64 IL2CPP test
  exercises the installed binding and guest output slots directly. These
  checks cover metadata queries only. They do not exercise virtual texture
  page streaming or GPU sampling.
- Linux Mono 6000.0–6000.7 supports TextCore generation handles. From
  6000.3 onward, temporary handles are retired together at repaint.
  In 6000.3–6000.7, TextLib can shape plain text with a single published
  FontAsset, report UTF-16 and glyph counts, and preserve visual order
  across bidirectional runs. In 6000.5–6000.7, parsed UTF-16 views stay valid
  until the next successful shape, measurement or retirement of their handle.
  The [measurement harness](../../../crates/crysirror-unity/src/native/bind/text_edit/shape/measure.rs)
  compares fixed-point widths, heights, line counts and width limits with
  the Linux 6000.7.0f1 player using authored glyph advances and break tables.
  The eight tested 6000.0–6000.7 Mono modules can measure plain text using
  one published font. The early three use the WhiteSpace enum. Later modules
  use a wrap flag. In 6000.2–6000.4, GetTextRenderingIndices maps glyphs
  to mesh and element indices. A space without ink has neither.
  In 6000.5–6000.7, GetNumCharactersThatFitWithinWidth
  counts UTF-16 units against a fixed-point limit, resetting accumulated
  width on a soft wrap. In 6000.6 and 6000.7, GetLineCount reads the last layout.
  Shaping alone produces no lines.
  [TextLib mesh generation](../../../crates/crysirror-unity/src/native/bind/text_edit/shape/mesh.rs)
  uses the same measurements. In 6000.0–6000.2, the caller receives managed
  arrays. In 6000.3–6000.7, the generation handle owns the mesh and glyph
  records. The managed atlas pass can update the unit UVs in place. A
  changed layout retires that storage. Glyph queries in 6000.5–6000.7
  include UTF-16 ranges and mesh indices. Earlier modules query line height
  through TextSelectionService. TextGenerationInfo exposes line metrics
  from 6000.6 and line start offsets from 6000.7.
  The [native mesh harness](../../../crates/crysirror-unity/src/native/bind/text_edit/shape/mesh/native.rs)
  supplies a single shaped run, authored breaks and font extents to the
  Linux 6000.7.0f1 player. It compares the vertex data before atlas lookup,
  line metrics, character indices and edits across soft wraps. Managed
  tests use an installed font. Neither test verifies final atlas sampling
  or rendered pixels. Independent style overrides, preprocessing, basic font
  feature mode, visibility limits, auto-sizing and ellipsis remain unsupported.
  In 6000.6 and 6000.7, the edit buffer supports UTF-16 selection replacement,
  deletion, alternate cursor moves and composition preview. Selection reads
  the last successfully shaped text, including after disposal of the input
  buffer. Logical offsets and glyph indices account for shared clusters
  and the end caret. The [caret harness](../../../crates/crysirror-unity/src/native/bind/text_edit/shape/navigation.rs)
  checks direction, cluster boundaries, selection collapse and paragraph
  commands. Unity 6000.0–6000.5 passes paragraph endpoints by reference,
  while 6000.6–6000.7 stores them on the generation handle and returns
  change flags. Cut uses the player's isolated GUI copy buffer. Tests
  compare plain UTF-16 runs and authored paragraph descriptors against
  managed calls and isolated 6000.7.0f1 Linux x64 player routines.
  In 6000.0–6000.5, `SelectCurrentWord` returns UTF-16 bounds. In 6000.6
  and 6000.7, `ComputeWordBounds` performs that query, and selection,
  movement and deletion by word update the editor state. The
  [word navigation code](../../../crates/crysirror-unity/src/native/bind/text_edit/shape/navigation/words.rs)
  handles whitespace, punctuation and the paragraph direction.
  `MoveLineStart` and `MoveLineEnd` use the paragraph containing the cursor
  and exclude its line terminator. The caret comparison supplies break tables
  to the native player and checks navigation on those tables.

  TextLib can load little-endian ICU common data, including a package with an
  eight-byte prefix. In 6000.5–6000.7, `TryLoadICUData` can retry after a failed
  load. The first successful package remains active for that guest. A layout
  keeps the break rules selected at shaping time. The [shared text reader](../../../crates/crysirror-text/src/font_face/icu.rs)
  uses the root char, word and line forward tables from ICU 73.2. It still
  uses ICU4X for dictionary refinement. Custom dictionary files, locale
  resource overrides, big-endian packages and other ICU data formats have
  not been verified.

  To reproduce the comparison on macOS, unpack `icudt73l.dat` from the
  [ICU 73.2 release](https://github.com/unicode-org/icu/releases/tag/release-73-2)
  and run `python3 crates/crysirror-unity/tools/textcore_breaks.py /path/to/icudt73l.dat target/icu26 --reference`.
  The [harness](../../../crates/crysirror-unity/tools/textcore_breaks.py)
  generates a second package with POSIX word and loose line rules. Set
  `ICU_PACKAGE` to each generated .dat and `ICU_BREAK_CASES` to its .dat.tsv
  for the ignored `reference_break_vectors` test in crysirror-text with
  `dictionary-segmentation` enabled. The 3,174 vectors use the macOS system
  ICU as the reference. The 6000.7.0f1 guest test checks the player's package
  registration independently. Set `UNITY_ICU_POSIX` to the variant.dat path
  when running the original managed font catalogue test.
  In 6000.6 and 6000.7, graphical line commands move the caret, extend
  selections and delete to the start of a wrapped row. The
  [pointer harness](../../../crates/crysirror-unity/src/native/bind/text_edit/shape/mesh/native.rs)
  checks cursor positions and hits against advances on plain left-to-right
  rows, including clicks exactly on a midpoint or selection endpoint.
  [Vertical selection](../../../crates/crysirror-unity/src/native/bind/text_edit/shape/mesh/vertical.rs)
  uses the generated advances and baseline distances. In 6000.0–6000.5
  the caller supplies the index and can retrieve a UTF-16 substring.
  In 6000.6–6000.7 the handle tracks the selection and the initial drag
  range for snapping to whole words or paragraphs. Page movement and
  borrowed word ranges are available in 6000.7. The latter use the raw
  word boundaries and omit segments containing only punctuation or space.
  With the Linux 6000.7.0f1 player, 25 layouts exercise 1,552 highlight
  ranges, 4,840 vertical actions and 3,231 drag steps. These comparisons
  use single-run left-to-right text. In 6000.0–6000.5 the managed parser
  supplies resolved [link spans](../../../crates/crysirror-unity/src/native/bind/text_edit/shape/mesh/links.rs).
  In 6000.6–6000.7 the [native parser](../../../crates/crysirror-unity/src/native/bind/text_edit/shape/rich.rs)
  handles `<link>`, `<a href>`, `<br>` and `<noparse>`. Link records
  expose the attribute value, ID and hyperlink flag. Generated glyphs
  carry IDs and hyperlink vertex colors. The [parser harness](../../../crates/crysirror-unity/src/native/bind/text_edit/shape/rich/native.rs)
  compares 24 inputs against the 6000.7.0f1 player, including nested
  links and UTF-16 surrogate pairs.
  FindIntersectingLink returns the ID of the first glyph containing
  the point. The player comparison covers 2,004 points with supplied
  spans, including shared edges and gaps between lines. In 6000.5–6000.7
  adjacent links share a rectangle until a line break or unlinked glyph.
  In 6000.7 GetIntersectingLinkText returns the displayed text from the
  first continuous run of that ID. Hover decoration and independent font
  styles are unsupported. Mixed-direction hit testing, desktop IME events
  and the final UI draw remain unverified.
- TextCore system font discovery is limited to outline faces published to
  the current client. Returned paths identify faces inside the player.
  Native desktop font directories remain private. Font substitution order,
  weight and italic fallback chains, and advanced line layout can differ
  from the original player.
- Explicitly stepped low-level 2D worlds in 6000.3–6000.7 support attached
  shapes, discrete collision response, contact queries and polling contact,
  hit and trigger events. Face contacts can carry two points with separate
  feature IDs, persistence and impulses. In 6000.7, contact and trigger
  events track the first overlap and last separation of shape groups.
  Open and closed chains expose segment handles, material changes and
  queries. Chains can update vertices in place from 6000.5. Worlds, bodies,
  shapes, chains and joints track owner objects and separate public and owner
  data. Distance, fixed, hinge, slider, wheel and relative joints apply
  impulses at the two anchor frames. Ignore joints suppress collisions.
  The solver supports polling force and torque threshold events. The
  6000.7 definitions can align anchors and axes at creation. The harness
  checks motion, off-centre impulses, force limits and handle lifetimes.
  Results may differ from Unity in coupled contacts and long joint chains.
  Body update events can be polled after simulation. World queries include
  filtered overlaps, ray and convex casts, and capsule moves with velocity
  clipping. The PhysicsCoreBodies harness exercises these queries, pair
  manifolds and two-body time of impact through the 6000.3–6000.7 managed
  assemblies. Unsorted hit order, bounds near the broad-phase margin and
  chain seams can differ from Unity. Time-of-impact queries are explicit.
  FixedUpdate and Update worlds advance in the corresponding player loop
  phases. Script worlds advance on explicit simulation. The harness checks
  both the built-in loop and a loop installed through PlayerLoop.SetPlayerLoop.
  It checks parent order, projection, disabled writes, recycled handles,
  interpolation and extrapolation through the original managed modules.
  From 6000.5 it also checks pre-script synchronization, custom planes and
  tween callbacks. In 6000.7, batch pose writes skip stale handles and
  reject duplicate or missing transforms and mixed worlds before changing
  poses. `GetOwnedTransforms` collects body transforms and transforms of
  shape and joint components, keeping each once in traversal order.
  In 6000.5–6000.7, the original managed transform watcher receives batched
  changes and separate parent hierarchy notifications. Tests check duplicate
  subscriptions, inherited changes, reentrant writes, unregistering and all
  four delivery modes. The harness sets nondefault modes in the host.
  Native dirty flags for animation and reparent operations need further
  player comparisons.

  During Mono startup the adapter resolves the project's low-level settings
  from Physics2DSettings in 6000.3–6000.4 or PhysicsCoreProjectSettings2D
  from 6000.5. It snapshots the world, body, shape, chain and joint
  definitions. Explicit constructors with `useSettings=false` retain the
  built-in defaults. Project contact filtering applies to both CanContact
  and simulation unless a world overrides it. Disabling automatic simulation
  leaves explicit stepping available.

  Reading a world definition returns current settings. Assigning one
  updates the existing world, retaining its handles, callback targets
  and simulation time. In 6000.7 a plane change listener sees the new
  transform plane before gravity changes. The extension-only write used
  by snapshot restoration preserves the solver state. Complete snapshot
  creation and restoration remain unsupported. Draw settings can travel
  in a definition, but debug geometry submission still needs a renderer.

  A body definition reads back the current pose and velocities. Writing
  the full definition preserves attached shapes and joints, invalidates
  old contacts and reapplies motion constraints. In 6000.7 the stored
  mass configuration is independent of the mass computed from shapes.
  An extension-only write can change the mass overrides and transform
  write mode without moving the body or replacing the current contact.

  `simulationWorkers` limits parallel work in the integration and pose
  update stages. Small worlds run serially. Joint, contact and managed
  event processing stay ordered. Run `tools/test_physics_core.py` from
  the Unity crate with `--workers 1` and `--workers 2` to check the
  effective count and motion of 517 bodies under both pool limits.

  The project length scale controls linear slop, speculative distance,
  the AABB margin and the large-world limit. The chain vertex check and
  capsule mover projection also scale their tolerances. A project with
  2.5 units per metre rejects a 0.008-unit edge accepted at unit scale.

  Safety locks default to enabled. World and member calls take per-world
  read or write guards. Mixed spans conservatively guard all live worlds.
  A simulation callback can read its own world. Turning the switch off
  leaves Rust storage synchronization in place. Tests exercise the managed
  switch, concurrent reader and writer exclusion, and cleanup on errors.
  Exact worker scheduling, contended callback ordering and native behavior
  on other platforms remain unverified. The 6000.7 harness also exercises
  world names, owner-key rejection, UTF-16 truncation and empty names.

  In 6000.5–6000.7, standalone PhysicsHandle values use a separate pool
  with world ID 65535. Single and batch creation share a free list.
  Destroying a handle increments its generation. Releasing a NativeArray
  leaves the handles it contained valid. The harness checks reuse order,
  stale and duplicate releases, invalid counts and allocator rejection.

  Tests decode authored manager records and exercise settings constructed
  by each original managed module, including a custom layer above 31.
  The two paths still need a combined test with a shipped project that
  references a custom asset. The default draw palette and scales use the
  6000.7 Linux player as reference. Earlier native players, debug rendering
  output and actual worker counts remain unverified. Transform jobs use
  a single executor. Platform-specific capacity limits remain unverified.
  Run [test_physics_core.py](../../../crates/crysirror-unity/tools/test_physics_core.py)
  with the Unity lib test binary, full player version and Managed directory.
  Transform targets set the center-of-mass velocity and angular velocity
  for the requested time interval. Explosions apply a signed impulse per
  unit of projected width, with distance falloff and off-center torque.
  Tests cover sleeping bodies, compound shapes and the 6000.7 trigger
  option. The native reference for these operations is the 6000.7 Linux
  player. Earlier builds were checked through their managed assemblies.
  Wind applies drag to circles, capsules and polygons, with lift on capsules
  and polygon edges. Off-centre loads exert torque. From 6000.6, wind and
  buoyancy accept shapes, bodies and bounds. Buoyancy uses the submerged
  area and centroid, with flow and damping limits per body. WakeTouching
  wakes sleeping contact neighbours even with reporting disabled. Trigger
  overlaps do not transfer wake. In 6000.7, mass, centre and inertia overrides
  survive a rebuild from shapes. Standalone chain segments can be built
  from 6000.5 and updated in place from 6000.7.
  Explicit steps invoke managed pre/post simulation hooks. Bodies, joints,
  contacts and triggers deliver events to weak callback targets. Scripts can
  reject contacts before solving. From 6000.7 they can also edit manifold
  points and normals. The harness checks changes to the physical response,
  unbinding a target during dispatch and collecting unreachable targets.
  Continuous collision detection clips fast dynamic bodies against static
  shapes. Enabling fast collisions on a body includes moving targets except
  other fast-collision bodies. The next step solves the clipped contact
  before integrating again. The 6000.3–6000.7 harness checks thin walls,
  one-sided edges, rotating capsules, moving barriers, rejected callbacks,
  swept triggers and per-body thresholds. Reset clears events and simulation
  time only when the world is empty and keeps its settings. The native
  reference was the 6000.7 Linux player. The harness runs the original
  managed assemblies against CrySirror.
  Contact recycling preserves the reference normal and projects the moving
  anchors onto it until the relative travel or rotation exceeds the limit.
  The world controls the distance. From 6000.5 either body can opt out.
  From 6000.3, contact frequency and damping control overlap recovery per
  substep. Contact speed caps the separation bias. Static contacts double
  the frequency after the substep cap. In 6000.7, bounce iterations revisit
  the contact graph and bounce propagation includes non-elastic neighbours.
  The harness checks resting compression, live tuning and a three-body
  collision. CrySirror reconstructs starting separation from the normal
  speed after advancing the bodies. Rotating, multi-point impacts can
  differ from the native solve.
  Warm starting uses the previous impulses for contacts and joint rows.
  The harness checks cumulative drift, rotation, separation, a stack and a
  hanging chain with warm starting on and off. Numerical comparisons
  with the native solvers are still pending. Joint debug drawing,
  project-specific settings and automatic scene updates still have gaps.
- Manual sub-emitters support immediate bursts. Delayed and repeating
  bursts, automatic events triggered by script, and exact parent curve
  sampling and random sequences still need work.
- ParticleSystem per-particle trails retain circular histories. The
  [Mono harness](../../../crates/crysirror-unity/src/native/bind/particles/trails.rs)
  checks SetTrails, GetTrails, Clear, three Simulate steps and both
  BakeTrailsMesh overloads on 2023.2.22f1 and eight 6000.0–6000.7 module
  sets with the 2019.4.9f1 core library. The Windows x64 2021.3.33f1
  [IL2CPP harness](../../../crates/crysirror-unity/src/player_il2cpp/engine_calls/lists/trails.rs)
  checks list identity and snapshot transfer. A separate comparison with
  the [player update function](../../../crates/crysirror-unity/src/native/bind/particles/trails/history.rs)
  checks all four slots through 11 steps and 63 seed and ratio cases.
  History sampling occurs at observed simulation steps and presentation.
  Intermediate substeps in a large time jump, detached trails after death,
  ribbon mode, dynamic texture offsets, randomized curves and gradients,
  and direct display of trail materials still need work. Baked geometry
  tests use authored points and do not establish game pixel parity.
- The [particle texture harness](../../../crates/crysirror-unity/src/native/bind/particles/texture_bake.rs)
  uses the original 2023.2.22f1 and 6000.0–6000.7 managed methods with
  the 2019.4.9f1 core library. It bakes a position stream with and without
  indices, switches between per-vertex and per-particle output, reads
  negative and above-one coordinates through GetPixel and checks texture
  reuse. It also compares a trail's coordinates and indices with the baked
  mesh. Isolated arithmetic blocks from the 6000.7.0f1 Linux x64 player
  provide 144 texture dimension cases and 12 billboard index cases.
  Stretched billboards, custom streams, complete mesh particle semantics,
  trail texture choice under all flags and float precision in GPU shaders
  remain unverified or incomplete. These tests exercise CPU readback.
- [VFX graph queries](../../../crates/crysirror-unity/src/native/bind/vfx/systems.rs)
  read system names, particle and spawn system names, output events and
  exposed coordinate spaces from the assigned asset. Tests call the
  original 2023.2.22f1 and eight 6000.0–6000.7 managed module sets with
  the 2019.4.9f1 core library and authored graph records. They check name
  order, duplicates, list reuse, missing IDs, null arguments and asset
  detachment. These queries do not establish simulation, computed bounds,
  GPU execution or rendering of VFX Graph systems.
- Unity 6 particle force fields expose nine parameter curves through the
  managed conversion routines. Applying those forces to live particle
  trajectories remains unsupported.
- AudioMixer snapshot transitions apply per-parameter curves for a single
  destination and normalize nonnegative weights for linear snapshot blends.
  Repeating the same single destination retains transition progress.
  If the start reference cannot resolve, the first serialized snapshot
  slot selects the initial state by GUID, even if the constant table has
  a different order. A null first slot leaves the mixer without a target.
  This does not establish the separate `HasValidSnapshots` status flag.
  The seven curve modes match 385 numeric samples from the Windows x64
  2021.3.33f1 player. Linux Mono 6000.0–6000.7 tests call the original
  managed APIs with test snapshots and check group gain and pitch. These
  tests do not exercise a physical audio device.
- Audio random-container metering uses the mixer PCM window. Meter decay
  and smoothing have not been matched against a hardware audio device.
- Early standalone builds use the CLR’s built-in core types. The 2.0–2.5 core libraries examined have a public key without the PublicKey flag and cannot be loaded directly.
- Experimental 5.6 SRP supports selected unlit draws, camera setup, light culling and submission. Later SRP paths cover selected 2017.4, 2018.2 and 2019.4.9 versions.
- The Universal Render Pipeline of 2019.4–2022.3 and 6000.0–6000.6 runs its own managed code; the shared renderer draws the scene it selects. The sun's shadows come from the renderer's screen-space mask, so transparent surfaces receive none. Of its post effects, bloom, tonemapping, colour adjustments, vignette, bokeh depth of field and the lookup table are shown; white balance, hue shift, the other grading curves, Gaussian depth of field, motion blur, lens distortion, chromatic aberration and grain are not. Shadows of additional lights and the clustered lights of Forward+ are not shown, and commands that render meshes into project textures are skipped with a warning. HDRP has no renderer path.
- The 2019.4 batch renderer uses the original v1 visibility arrays.
  The newer v2 ABI uses draw commands. Indirect and procedural submissions,
  non-camera culling views and arbitrary shader metadata remain unsupported.
- `GraphicsStateCollection` (6000.0–6000.7), VFX Graph (2019.1–6000.7 CPU state/spawner APIs), `RayTracingAccelerationStructure`/`RayTracingShader` (`Experimental.Rendering` and `Rendering` namespaces), `AudioRandomContainer`/`AudioSource.resource`, `ArticulationBody` (including analytical dense Jacobian, gravity and drive-force queries), `TextureMipmapLimitGroups`, selected `LowLevelPhysics2D` geometry queries (6000.3+) and desktop-safe `AndroidJNI` stubs are bound; GPU compute shader execution, hardware DXR ray tracing and HDRP remain outside the software/CPU player path. Any remaining unbound call raises an error that names it.

<!-- vndb:begin -->

## Unverified games (3,107)

[VNDB catalog](../README.md#vndb-catalog) · 2026-12-15 · Unity

At least one release uses the listed engine. **Unverified** means this page has no CrySirror run result for that game.

| Browse by title | Games |
| --- | ---: |
| [10 Days with My Devil – Change your image](../games/unity/01.md) | 400 |
| [Changye de Bianji – Fain Inbuden &#126;Uruwashiki](../games/unity/02.md) | 400 |
| [Fairy Boyfriend Otome Ro – Intou Yobanashi &#126;Ai to S](../games/unity/03.md) | 400 |
| [Intoxicant – Mercury Elopement Syndro](../games/unity/04.md) | 400 |
| [Merry Bunny Garden – Project Stormwatch's 202](../games/unity/05.md) | 400 |
| [Prolegomena To a Hyperdi – Spiritual Bond ～Breaking](../games/unity/06.md) | 400 |
| [Spiritus Sanctus – Traveler - The AI Story](../games/unity/07.md) | 400 |
| [Travel through the adult – Zvychajnyj den'](../games/unity/08.md) | 307 |

<!-- vndb:end -->

## Implementation and references

- [Adapter guide](../../../crates/crysirror-unity/README.md)
- [Implementation](../../../crates/crysirror-unity/src)
- [Installed-game detector](../../../crates/crysirror-launch/src/detect/unity.rs)
- [Managed runtime (.NET) guide](../../../crates/crysirror-dotnet/README.md)
- [IL2CPP compatibility guide](../../../crates/crysirror-il2cpp/README.md)

