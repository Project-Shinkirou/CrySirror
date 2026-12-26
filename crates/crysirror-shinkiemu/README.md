# ShinkiEMU adapter

All logical engines share the host font picker, clocked null audio option and
headless simulation rate and optional scene text. A patch can supply a game-relative font under the
game root. The host picker can also supply an absolute path.

Engine-specific settings are declared in each implementation's configuration
schema. Use the following settings only where the selected schema offers them.

| Engines | Options |
| --- | --- |
| AVG32, RealLive, RFVP, NScripter, N2System | `nls` |
| SoftPAL | `nls`, `lang` |
| BGI | `nls`, `font_face_index`, `hidpi_text` |
| CMVS | `nls`, `font_face_index` |
| Siglus | `font_face_index` |
| KiriKiri | `locale`, `launch_arguments` |
| QLIE | `font_locale`, `mixed_resource_names`, `skip_disc_check` |
| CM3D2, COM3D2, Unity, Naughty Dog | `rendering_path` |

The RFVP integrated runtime uses the selected encoding for HCB detection
and gameplay. Its native font override applies to the default font. External
RFVP subtitle maps are not implemented in the CrySirror adapter.
