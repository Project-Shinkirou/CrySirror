# Optional scene captions

Set the advanced screen_text option only when the player wants to expose text
nodes to the host. It is off by default. The host may use its selected translation
service. Text may include UI labels. Only explicit TextRun nodes in the shared
SceneState are available. Rendering to sprites or glyph surfaces does not imply
text support. No image recognition or script modification occurs.

A compatible host advertises shinki.emu.caption version 2. This adapter samples
on the owner thread at most once per 90 ms, apart from restores. It orders
candidate runs by screen position, previews changes and publishes stable
snapshots as screen text, outside the narrative context. It never edits the
original script, saved state, backlog or pixels.

The synthetic adapter test covers publication, identity on restore and clearing.
The manifest check covers all logical entries. These are not per-game rendering
or coverage results.
