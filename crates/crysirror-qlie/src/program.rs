use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
mod line;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Instruction {
    pub op: String,
    pub args: Vec<String>,
    pub line: usize,
    pub end: Option<usize>,
    pub alternate: Option<usize>,
    pub preprocess: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Program {
    pub path: String,
    pub code: Vec<Instruction>,
    pub labels: BTreeMap<String, usize>,
    pub includes: Vec<String>,
    pub inline_includes: bool,
    ///Native label origin in its physical source file (zero based). Native
    ///saved positions are relative line plus a UTF16 command column.
    #[serde(default)]
    pub native_labels: BTreeMap<String, usize>,
    #[serde(default)]
    pub native_columns: BTreeMap<usize, [usize; 2]>,
}
pub fn decode_text(bytes: &[u8]) -> Result<String> {
    ensure!(bytes.len() <= 16 * 1024 * 1024, "QLIE text size limit");
    if bytes.starts_with(&[0xff, 0xfe]) || bytes.iter().take(512).any(|b| *b == 0) {
        let bytes = bytes.strip_prefix(&[0xff, 0xfe]).unwrap_or(bytes);
        ensure!(bytes.len() % 2 == 0, "QLIE odd UTF16 source");
        String::from_utf16(
            &bytes
                .chunks_exact(2)
                .map(|p| u16::from_le_bytes([p[0], p[1]]))
                .collect::<Vec<_>>(),
        )
        .context("QLIE UTF16 source")
    } else {
        encoding_rs::SHIFT_JIS
            .decode_without_bom_handling_and_without_replacement(bytes)
            .map(|s| s.into_owned())
            .context("QLIE CP932 source")
    }
}
/// Commas inside quoted strings, expressions or array subscripts are data.
pub fn arguments(source: &str) -> Result<Vec<String>> {
    split_arguments(source, None)
}

fn split_arguments(source: &str, raw_tail_after: Option<usize>) -> Result<Vec<String>> {
    let mut quote = false;
    let mut depth = 0i32;
    let mut start = 0;
    let mut out = Vec::new();
    for (i, c) in source.char_indices() {
        match c {
            '"' => quote = !quote,
            '(' | '[' if !quote => depth += 1,
            ')' | ']' if !quote => {
                depth -= 1;
                ensure!(depth >= 0, "QLIE expression delimiter");
            }
            ',' if !quote && depth == 0 => {
                out.push(source[start..i].trim().into());
                if raw_tail_after == Some(out.len()) {
                    out.push(source[i + 1..].trim().into());
                    return Ok(out);
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    ensure!(!quote && depth == 0, "QLIE unterminated argument");
    out.push(source[start..].trim().into());
    Ok(out)
}
/// Native data splitter (4E65B4), distinct from expression argument parsing.
/// Delimiters inside quotes or balanced {}, () and [] remain part of a field;
/// quote characters are retained for the caller's subsequent format pass.
pub fn split_native(source: &str, delimiter: &str, strip_space: bool, raw: bool) -> Vec<String> {
    let separator = delimiter.chars().next();
    let mut result = Vec::new();
    let mut value = String::new();
    let mut quoted = false;
    let mut depth = 0i32;
    let mut chars = source.chars().peekable();
    let mut last = None;
    while let Some(c) = chars.next() {
        last = Some(c);
        if c == '\r' && chars.peek() == Some(&'\n') {
            chars.next();
            last = Some('\n');
            result.push(std::mem::take(&mut value));
            continue;
        }
        if strip_space && matches!(c, ' ' | '\t' | '\u{a0}') {
            continue;
        }
        if !raw {
            if c == '"' {
                quoted = !quoted;
            }
            if matches!(c, '{' | '(' | '[') {
                depth += 1;
            }
            if matches!(c, '}' | ')' | ']') {
                depth -= 1;
            }
        }
        if !quoted && depth == 0 && Some(c) == separator {
            result.push(std::mem::take(&mut value));
        } else {
            value.push(c);
        }
    }
    if !value.is_empty() {
        result.push(value);
    }
    if last.is_some() && last == separator {
        result.push(String::new());
    }
    result
}
fn recover_cp932_name(name: &str) -> Option<String> {
    if name.is_ascii() {
        return None;
    }
    let (bytes, _, errors) = encoding_rs::GBK.encode(name);
    if errors {
        return None;
    }
    let decoded = encoding_rs::SHIFT_JIS.decode_without_bom_handling_and_without_replacement(&bytes)?;
    (decoded != name).then(|| decoded.into_owned())
}

/// Some localized scripts contain original CP932 resource bytes decoded as GBK.
pub(crate) fn recovered_resource_names(name: &str) -> impl Iterator<Item = String> {
    // Keep the search prefix intact when only the final component was
    // decoded using the other code page.
    let basename = name.rsplit_once(['/', '\\']).and_then(|(prefix, component)| {
        recover_cp932_name(component).map(|decoded| format!("{prefix}/{decoded}"))
    });
    [recover_cp932_name(name), basename].into_iter().flatten()
}

pub fn canonical(path: &str) -> Result<String> {
    let mut components = Vec::new();
    let path = path.replace('\\', "/");
    ensure!(
        !path.starts_with('/') && !path.contains(':') && !path.contains('\0'),
        "QLIE relative resource path"
    );
    for c in path.split('/') {
        match c {
            "" | "." => {}
            ".." => {
                ensure!(components.pop().is_some(), "QLIE path escapes game root");
            }
            _ => components.push(c),
        }
    }
    // The native CP932 namespace uses composed kana. macOS loose filenames
    // commonly arrive decomposed; normalize only the logical lookup key and
    // retain the original storage spelling separately in Config.assets.
    Ok(icu_normalizer::ComposingNormalizerBorrowed::new_nfc()
        .normalize(&components.join("/"))
        .to_ascii_lowercase())
}
impl Program {
    /// Opt-in for the common QLIE DVD verification module. Leave its labels
    /// and instruction positions intact so other script references remain valid.
    pub(crate) fn skip_optical_media_check(&mut self) -> Result<()> {
        if self.path.rsplit('/').next() != Some("dvdmediacheck.s")
            || !self.labels.contains_key("@@!dvdmediacheck_mediafile")
            || !self.labels.contains_key("@@!dvdmediacheck_file")
        {
            return Ok(());
        }

        for (label, needs_result) in [
            ("@@!dvdmediacheck", false),
            ("@@!dvdmediacheck_checkauthvalue", true),
            ("@@!dvdmediacheck_checkauthfile", true),
        ] {
            let Some(&start) = self.labels.get(label) else { continue };
            let count = if needs_result { 2 } else { 1 };
            let body = self.code.get_mut(start..start + count)
                .context("QLIE DVD verification entry has no body")?;
            for instruction in &mut *body {
                instruction.args.clear();
                instruction.end = None;
                instruction.alternate = None;
                instruction.preprocess = false;
            }
            if needs_result {
                body[0].op = "cal".into();
                body[0].args.push("ResultInt[0]=1".into());
            }
            body[count - 1].op = "ret".into();
        }
        Ok(())
    }

    pub fn parse(path: &str, bytes: &[u8]) -> Result<Self> {
        Self::parse_text(path, &decode_text(bytes)?)
    }
    pub fn parse_text(path: &str, text: &str) -> Result<Self> {
        Self::parse_source(path, text, true)
    }
    pub(crate) fn parse_inline(path: &str, text: &str) -> Result<Self> {
        Self::parse_source(path, text, false)
    }
    fn parse_source(path: &str, text: &str, file_admission: bool) -> Result<Self> {
        ensure!(
            text.len() <= line::MAX_TEXT_BYTES,
            "QLIE parsed text size limit"
        );
        let mut p = Self {
            path: canonical(path)?,
            code: Vec::new(),
            labels: BTreeMap::new(),
            includes: Vec::new(),
            inline_includes: false,
            native_labels: BTreeMap::new(),
            native_columns: BTreeMap::new(),
        };
        let mut blocks: Vec<(usize, Option<usize>)> = Vec::new();
        let mut preprocess = true;
        let lines = if file_admission {
            line::admit(text)?
        } else {
            line::split(text)?
        };
        for (line, admitted) in lines.iter().enumerate() {
            let source = admitted.trim_matches(|c: char| c <= '\u{20}');
            let leading =
                admitted.len() - admitted.trim_start_matches(|c: char| c <= '\u{20}').len();
            let source_column = admitted[..leading].encode_utf16().count();
            if source.is_empty() {
                if preprocess {
                    p.code.push(Instruction {
                        op: "blank".into(),
                        args: vec![],
                        line: line + 1,
                        end: None,
                        alternate: None,
                        preprocess: true,
                    });
                }
                continue;
            }
            if let Some(include) = source.strip_prefix("@@@") {
                p.includes
                    .push(include.trim_start_matches('!').trim().to_owned());
                if !include.starts_with('!') {
                    p.inline_includes = true;
                    p.code.push(Instruction {
                        op: "include".into(),
                        args: vec![include.trim().to_owned()],
                        line: line + 1,
                        end: None,
                        alternate: None,
                        preprocess: false,
                    });
                }
                continue;
            }
            if source.starts_with("@@") {
                preprocess = !source.starts_with("@@!");
                p.labels.insert(source.to_ascii_lowercase(), p.code.len());
                p.native_labels.insert(source.to_ascii_lowercase(), line);
                continue;
            }
            // Editor profile marker at the beginning of a script, not dialogue.
            if p.labels.is_empty() && source.parse::<u8>().is_ok() {
                continue;
            }
            if source.starts_with('\\') {
                let mut starts = Vec::new();
                let mut quote = false;
                for (i, c) in source.char_indices() {
                    if c == '"' {
                        quote = !quote;
                    } else if c == '\\' && !quote {
                        starts.push(i);
                    }
                }
                starts.push(source.len());
                for span in starts.windows(2) {
                    let raw = source[span[0] + 1..span[1]].trim();
                    let command = raw.split(',').next().unwrap_or("").chars().take(64).collect::<String>();
                    // subp gives the callee the remaining text as a single
                    // parameter. Its dialogue punctuation is outside the argument grammar.
                    let raw_tail_after = command.eq_ignore_ascii_case("subp").then_some(3);
                    let mut a = split_arguments(raw, raw_tail_after).with_context(|| {
                        format!("QLIE command {command} at {path}:{}", line + 1)
                    })?;
                    // A final comma terminates a native command, including
                    // `\scp,sl,\?v,...`. Interior placeholders and quoted
                    // empty strings remain actual argument fields.
                    while a.last().is_some_and(|value| value.is_empty()) {
                        a.pop();
                    }
                    if a.is_empty() {
                        continue;
                    }
                    let op = a.remove(0).to_ascii_lowercase();
                    if op == "then" {
                        continue;
                    }
                    let pc = p.code.len();
                    p.native_columns.insert(
                        pc,
                        [
                            source_column + source[..span[0]].encode_utf16().count(),
                            source_column + source[..span[1]].encode_utf16().count(),
                        ],
                    );
                    if matches!(op.as_str(), "if" | "for" | "case") {
                        blocks.push((pc, None));
                    }
                    if op == "else" {
                        let block = blocks.last_mut().context("QLIE else without block")?;
                        ensure!(block.1.is_none(), "QLIE duplicate else");
                        p.code[block.0].alternate = Some(pc + 1);
                        block.1 = Some(pc);
                    }
                    let mut instruction = Instruction {
                        op: op.clone(),
                        args: a,
                        line: line + 1,
                        end: None,
                        alternate: None,
                        preprocess,
                    };
                    if op == "end" {
                        let (start, other) = blocks.pop().context("QLIE end without block")?;
                        p.code[start].end = Some(pc + 1);
                        if let Some(other) = other {
                            p.code[other].end = Some(pc + 1);
                        }
                        instruction.end = Some(start);
                    }
                    p.code.push(instruction);
                }
            } else {
                // Reader replacements run before expression/command parsing.
                // Caret macros are raw reader text too: their field values may
                // contain punctuation such as an unmatched `]` (addpri:]).
                // Preserve the complete line for rep rules, then parse the
                // resulting native commands when Machine::inject admits them.
                let (op, args) = ("text".into(), vec![source.into()]);
                p.code.push(Instruction {
                    op,
                    args,
                    line: line + 1,
                    end: None,
                    alternate: None,
                    preprocess,
                });
            }
            ensure!(p.code.len() <= 1_000_000, "QLIE instruction count limit");
        }
        for (pc, instruction) in p.code.iter().enumerate() {
            p.native_columns.entry(pc).or_insert_with(|| {
                [
                    0,
                    lines
                        .get(instruction.line.saturating_sub(1))
                        .map_or(0, |line| line.encode_utf16().count()),
                ]
            });
        }
        ensure!(blocks.is_empty(), "QLIE unclosed block in {path}");
        Ok(p)
    }
}

#[cfg(test)]
#[test]
fn disc_override_keeps_labels_and_only_changes_the_dvd_module() {
    let source = r#"@@!DVDMediaCheck
\draw
\ret
@@!DVDMediaCheck_CheckAuthFile
\draw
\ret
@@!DVDMediaCheck_MediaFile
\ret
@@!DVDMediaCheck_File
\ret"#;
    let mut p = Program::parse_text("script/dvdmediacheck/dvdmediacheck.s", source).unwrap();
    let labels = p.labels.clone();
    let count = p.code.len();
    p.skip_optical_media_check().unwrap();
    assert_eq!(p.labels, labels);
    assert_eq!(p.code.len(), count);
    assert_eq!(p.code[labels["@@!dvdmediacheck"]].op, "ret");
    let check = labels["@@!dvdmediacheck_checkauthfile"];
    assert_eq!(p.code[check].args, ["ResultInt[0]=1"]);
    assert_eq!(p.code[check + 1].op, "ret");
    let mut other = Program::parse_text("script/other.s", source).unwrap();
    other.skip_optical_media_check().unwrap();
    assert_eq!(other.code[labels["@@!dvdmediacheck"]].op, "draw");
}
