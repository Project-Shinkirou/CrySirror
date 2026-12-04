# CrySirror WMV/WMA notices

CrySirror-authored code is covered by the Mozilla Public License 2.0 (`LICENSE`).
The WMA Professional and Lossless implementations and Professional tables in
`src/wma/pro.rs`, `src/wma/lossless.rs`, and `src/wma/pro_tables.rs` are marked
`LGPL-2.1-or-later`. CrySirror ports those implementations to Rust using its
own bitreader, VLC, and MDCT code. The core links the Rust modules, not an
FFmpeg shared library. The LGPL 2.1 text is `COPYING.LGPLv2.1` here and
`LGPL-2.1.txt` in the ShinkiEMU package.

The WMA Lossless source records FFmpeg `n7.1` as a reference. The links below
use that tag's exact commit (`b08d7969c550a804a59511c7b83f2dd8cc0499b8`).
For Professional and its tables, this is a reference snapshot for the named
files and their notices; the original port does not specify a revision.

| FFmpeg source file | Original copyright notice |
| --- | --- |
| [`wmaprodec.c`](https://github.com/FFmpeg/FFmpeg/blob/b08d7969c550a804a59511c7b83f2dd8cc0499b8/libavcodec/wmaprodec.c) | Copyright (c) 2007 Baptiste Coudurier, Benjamin Larsson, Ulion; Copyright (c) 2008 - 2011 Sascha Sommer, Benjamin Larsson |
| [`wmaprodata.h`](https://github.com/FFmpeg/FFmpeg/blob/b08d7969c550a804a59511c7b83f2dd8cc0499b8/libavcodec/wmaprodata.h) | Copyright (c) 2007 Baptiste Coudurier, Benjamin Larsson, Ulion; Copyright (c) 2008 - 2009 Sascha Sommer |
| [`wmalosslessdec.c`](https://github.com/FFmpeg/FFmpeg/blob/b08d7969c550a804a59511c7b83f2dd8cc0499b8/libavcodec/wmalosslessdec.c) | Copyright (c) 2007 Baptiste Coudurier, Benjamin Larsson, Ulion; Copyright (c) 2008 - 2011 Sascha Sommer, Benjamin Larsson; Copyright (c) 2011 Andreas Öman; Copyright (c) 2011 - 2012 Mashiat Sarker Shakkhar |
| [`lossless_audiodsp.c`](https://github.com/FFmpeg/FFmpeg/blob/b08d7969c550a804a59511c7b83f2dd8cc0499b8/libavcodec/lossless_audiodsp.c) | Copyright (c) 2007 Benjamin Zores <ben@geexbox.org>, based upon libdemac from Dave Chapman |

For ShinkiEMU, obtain the exact CrySirror checkout recorded in `core.json`
(standalone) or `origin.json` (Manager input). The `.rs` files in that checkout
are the buildable, replaceable source. See the adapter's `MODIFICATIONS.md` for
build instructions and the process to rebuild the library with modified modules.
