# CrySirror on ShinkiEMU ABI v4, 2026-12-24

Windows x86-64, upstream `b234056f3b9777c3437fcf8754c36b6d9270124f`
integrated into producer `25151a42dd4ef6a140b1904d72fdd34b118a01f1`.
The optimized Cargo dev build used the producer SDK and renderer pins.
All fixtures below were synthetic. Headless sessions used `nullaudiodevice`.

## Core selection and sessions

The exported query rejected v3 and returned layout 2 for v4. The package
kept the original 33 entries and appended `crysirror-yu-ris`. Direct ABI
selection, open, state query and close succeeded for the following inputs.

| Input | Logical canvas |
| --- | --- |
| Loose ERIS bootstrap and title definitions | 800 × 600 |
| Standalone YST project ending at SYSTEM_START | 640 × 480 |
| Plain compiled 0.495 ysbin with one END instruction | 320 × 240 |

Manager 0.7.0 rejected the standalone YST and compiled fixtures at its
directory probe before loading the library. Its public format rules cover
specific YSTB and YPF headers. Direct sessions do not establish library
discovery in Manager. Script version 119 was tested at the unit level only.
The original-project test requires an owner-provided compiled directory.

## Manager comparison

Manager 0.7.0 headless ran the released 0.2.0-shinki-13 library and the
integrated library against the same TyranoScript stop script, NScripter
click script, NScripter save/load script and single-frame Flash movie.
Each run consumed four input messages over twelve host samples. Final
pixel hashes matched per fixture. The stop and click fixtures ended on
the same blank frame. Acquired frame counts varied between runs. These
observations cover short startup sequences only.

At a fixed disposable game path the old library saved NScripter variable
%5 as 123. The candidate initialized it to 999, loaded the original private
slot and saved a new slot containing 123. The old file digest was unchanged.
This checks only the CrySirror private save format.

No commercial games, mobile devices, Metal or performance benchmarks
were part of these checks.
