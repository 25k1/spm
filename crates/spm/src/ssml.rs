use thiserror::Error;

use crate::utterance::Utterance;
use crate::voice::Voice;

const BREAK_STRENGTHS: [(&str, i32); 6] = [("none", 0), ("x-weak", 100), ("weak", 200), ("medium", 400), ("strong", 700), ("x-strong", 1000)];
const RATES: [(&str, i32); 5] = [("x-slow", 10), ("slow", 30), ("medium", 50), ("fast", 70), ("x-fast", 90)];
const PITCHES: [(&str, i32); 5] = [("x-low", 10), ("low", 30), ("medium", 50), ("high", 70), ("x-high", 90)];
const VOLUMES: [(&str, i32); 6] = [("silent", 0), ("x-soft", 20), ("soft", 40), ("medium", 60), ("loud", 80), ("x-loud", 100)];
const SPELLED: [&str; 4] = ["characters", "spell-out", "letters", "verbatim"];
const SILENT: [&str; 4] = ["desc", "lexicon", "meta", "metadata"];
const DEFAULT_BREAK: i32 = 400;
const PARAGRAPH_BREAK: i32 = 400;
const ENTITIES: [(&str, &str); 5] = [("amp", "&"), ("lt", "<"), ("gt", ">"), ("quot", "\""), ("apos", "'")];

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SsmlError {
    #[error("<{0}> is not closed")]
    ElementNotClosed(String),
    #[error("line {line}: {start} is not closed")]
    SectionNotClosed { line: usize, start: &'static str },
    #[error("line {0}: a tag is not closed")]
    TagNotClosed(usize),
    #[error("line {line}: malformed tag <{tag}>")]
    MalformedTag { line: usize, tag: String },
    #[error("line {line}: </{closing}> does not close {}", .open.as_ref().map_or_else(|| "any element".to_owned(), |o| format!("<{o}>")))]
    Mismatch { line: usize, closing: String, open: Option<String> },
}

fn level(value: &str, levels: &[(&str, i32)]) -> Option<i32> {
    levels.iter().find(|(name, _)| *name == value).map(|&(_, v)| v)
}

fn number(text: &str) -> Option<f64> {
    let negative = text.starts_with('-');
    let text = if negative || text.starts_with('+') { &text[1..] } else { text };
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    if whole.is_empty() && fraction.is_empty() {
        return None;
    }
    let mut value = 0.0;
    for c in whole.bytes() {
        if !c.is_ascii_digit() {
            return None;
        }
        value = value * 10.0 + f64::from(c - b'0');
    }
    let mut scale = 1.0;
    for c in fraction.bytes() {
        if !c.is_ascii_digit() {
            return None;
        }
        scale /= 10.0;
        value += f64::from(c - b'0') * scale;
    }
    Some(if negative { -value } else { value })
}

#[expect(clippy::cast_possible_truncation)]
fn rounded(v: f64) -> i32 {
    v.round() as i32
}

fn character_reference(name: &str) -> Option<char> {
    let rest = name.strip_prefix('#')?;
    let (digits, radix) = match rest.strip_prefix(['x', 'X']) {
        Some(hex) => (hex, 16),
        None => (rest, 10),
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
        return None;
    }
    let code = u32::from_str_radix(digits, radix).ok()?;
    if code == 0 {
        return None;
    }
    char::from_u32(code)
}

fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        if let Some(semicolon) = rest.find(';') {
            let name = &rest[1..semicolon];
            let known = ENTITIES.iter().find(|(n, _)| *n == name).map(|&(_, t)| t.to_owned());
            if let Some(replacement) = known.or_else(|| (name.len() > 1).then(|| character_reference(name)).flatten().map(String::from)) {
                out.push_str(&replacement);
                rest = &rest[semicolon + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

fn local_name(name: &str) -> &str {
    name.split_once(':').map_or(name, |(_, local)| local)
}

fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r')
}

struct Tag<'a> {
    name: &'a str,
    attributes: Vec<(&'a str, String)>,
    closing: bool,
    empty: bool,
}

impl Tag<'_> {
    fn attribute(&self, key: &str) -> Option<&str> {
        self.attributes.iter().find(|(name, _)| local_name(name) == key).map(|(_, v)| v.as_str())
    }
}

fn parse_tag(mut body: &str) -> Option<Tag<'_>> {
    let closing = body.starts_with('/');
    if closing {
        body = &body[1..];
    }
    let empty = body.ends_with('/');
    if empty {
        body = &body[..body.len() - 1];
    }
    let b = body.as_bytes();
    let mut i = 0;
    while i < b.len() && !is_space(b[i]) {
        i += 1;
    }
    let mut tag = Tag { name: &body[..i], attributes: Vec::new(), closing, empty };
    if tag.name.is_empty() {
        return None;
    }
    loop {
        while i < b.len() && is_space(b[i]) {
            i += 1;
        }
        if i == b.len() {
            return Some(tag);
        }
        let start = i;
        while i < b.len() && b[i] != b'=' && !is_space(b[i]) {
            i += 1;
        }
        let key = &body[start..i];
        while i < b.len() && is_space(b[i]) {
            i += 1;
        }
        if i == b.len() || b[i] != b'=' {
            return None;
        }
        i += 1;
        while i < b.len() && is_space(b[i]) {
            i += 1;
        }
        if i == b.len() || (b[i] != b'"' && b[i] != b'\'') {
            return None;
        }
        let quote = b[i];
        i += 1;
        let end = i + body[i..].bytes().position(|c| c == quote)?;
        tag.attributes.push((key, decode(&body[i..end])));
        i = end + 1;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Content {
    Speak,
    Spell,
    Skip,
}

struct Open {
    name: String,
    pops: bool,
    pause_after: i32,
    content: Content,
}

struct Builder<'a> {
    source: &'a str,
    utterance: Utterance,
    pending: String,
    open: Vec<Open>,
}

impl Builder<'_> {
    fn run(mut self) -> Result<Utterance, SsmlError> {
        let mut i = 0;
        while i < self.source.len() {
            if self.source.as_bytes()[i] != b'<' {
                let next = self.source[i..].find('<').map_or(self.source.len(), |n| i + n);
                let text = decode(&self.source[i..next]);
                self.add_text(&text);
                i = next;
                continue;
            }
            i = self.markup(i)?;
        }
        if let Some(open) = self.open.last() {
            return Err(SsmlError::ElementNotClosed(open.name.clone()));
        }
        self.flush();
        Ok(self.utterance)
    }

    fn line(&self, at: usize) -> usize {
        1 + self.source[..at].matches('\n').count()
    }

    fn skip_to(&mut self, at: usize, start: &'static str, end: &str, keep: bool) -> Result<usize, SsmlError> {
        let from = at + start.len();
        let Some(close) = self.source[from..].find(end).map(|c| from + c) else {
            return Err(SsmlError::SectionNotClosed { line: self.line(at), start });
        };
        if keep {
            let text = &self.source[from..close];
            self.add_text(text);
        }
        Ok(close + end.len())
    }

    fn markup(&mut self, at: usize) -> Result<usize, SsmlError> {
        let rest = &self.source[at..];
        if rest.starts_with("<!--") {
            return self.skip_to(at, "<!--", "-->", false);
        }
        if rest.starts_with("<![CDATA[") {
            return self.skip_to(at, "<![CDATA[", "]]>", true);
        }
        if rest.starts_with("<?") {
            return self.skip_to(at, "<?", "?>", false);
        }
        if rest.starts_with("<!") {
            return self.skip_to(at, "<!", ">", false);
        }
        let Some(close) = rest.find('>') else { return Err(SsmlError::TagNotClosed(self.line(at))) };
        let body = &rest[1..close];
        let Some(tag) = parse_tag(body) else { return Err(SsmlError::MalformedTag { line: self.line(at), tag: body.to_owned() }) };
        if tag.closing {
            match self.open.last() {
                Some(open) if open.name == tag.name => {
                    let open = self.open.pop().unwrap_or_else(|| unreachable!());
                    self.end(&open);
                }
                last => {
                    return Err(SsmlError::Mismatch { line: self.line(at), closing: tag.name.to_owned(), open: last.map(|o| o.name.clone()) });
                }
            }
        } else {
            let element = self.start(&tag);
            if tag.empty {
                self.end(&element);
            } else {
                self.open.push(element);
            }
        }
        Ok(at + close + 1)
    }

    fn content(&self) -> Content {
        self.open.last().map_or(Content::Speak, |o| o.content)
    }

    fn add_text(&mut self, text: &str) {
        if self.content() == Content::Skip || text.is_empty() {
            return;
        }
        if self.content() == Content::Spell {
            self.flush();
            self.utterance.spell(text);
            return;
        }
        self.pending.push_str(text);
    }

    fn flush(&mut self) {
        if !self.pending.is_empty() {
            self.utterance.text(&self.pending);
        }
        self.pending.clear();
    }

    fn start(&mut self, tag: &Tag<'_>) -> Open {
        let mut element = Open { name: tag.name.to_owned(), pops: false, pause_after: 0, content: self.content() };
        let name = local_name(tag.name);
        self.flush();
        match name {
            "break" => {
                let mut milliseconds = DEFAULT_BREAK;
                if let Some(time) = tag.attribute("time") {
                    if let Some(ms) = duration(time) {
                        milliseconds = ms;
                    }
                } else if let Some(strength) = tag.attribute("strength") {
                    milliseconds = level(strength, &BREAK_STRENGTHS).unwrap_or(DEFAULT_BREAK);
                }
                self.utterance.pause(milliseconds.clamp(0, Utterance::LONGEST_BREAK));
            }
            "mark" => {
                if let Some(mark) = tag.attribute("name") {
                    self.utterance.mark(mark);
                }
            }
            "prosody" => {
                self.begin_changes(&mut element);
                if let Some(rate) = tag.attribute("rate") {
                    self.change("rate", rate, &RATES, false);
                }
                if let Some(pitch) = tag.attribute("pitch") {
                    self.change("tune", pitch, &PITCHES, false);
                }
                if let Some(volume) = tag.attribute("volume") {
                    self.change("volume", volume, &VOLUMES, true);
                }
            }
            "voice" => {
                if let Some(voice) = tag.attribute("name").and_then(Voice::from_id) {
                    self.begin_changes(&mut element);
                    self.utterance.set("voice", i32::try_from(voice.index()).unwrap_or(0));
                }
            }
            "say-as" => {
                let kind = tag.attribute("interpret-as").unwrap_or("");
                if SPELLED.contains(&kind) {
                    element.content = Content::Spell;
                } else if matches!(kind, "digits" | "cardinal" | "number") {
                    self.begin_changes(&mut element);
                    self.utterance.set("numbers", i32::from(kind != "digits"));
                }
            }
            "sub" => {
                if let Some(alias) = tag.attribute("alias") {
                    self.add_text(alias);
                    element.content = Content::Skip;
                }
            }
            "p" | "paragraph" => element.pause_after = PARAGRAPH_BREAK,
            _ if SILENT.contains(&name) => element.content = Content::Skip,
            _ => {}
        }
        element
    }

    fn end(&mut self, element: &Open) {
        self.flush();
        if element.pops {
            self.utterance.pop();
        }
        if element.pause_after > 0 {
            self.utterance.pause(element.pause_after);
        }
    }

    fn begin_changes(&mut self, element: &mut Open) {
        if element.pops {
            return;
        }
        self.utterance.push();
        element.pops = true;
    }

    fn change(&mut self, setting: &str, value: &str, levels: &[(&str, i32)], absolute_numbers: bool) {
        if value == "default" {
            self.utterance.reset(setting);
            return;
        }
        if let Some(known) = level(value, levels) {
            self.utterance.set(setting, known);
            return;
        }
        let signed = value.starts_with(['+', '-']);
        if let Some(percent) = value.strip_suffix('%') {
            let Some(percent) = number(percent) else { return };
            let relative = if signed { percent } else { percent - 100.0 };
            self.utterance.adjust(setting, rounded(relative.clamp(-100.0, 100.0)));
            return;
        }
        let Some(plain) = number(value) else { return };
        if absolute_numbers && !signed {
            self.utterance.set(setting, rounded(plain.clamp(0.0, 100.0)));
        } else if !signed && plain >= 0.0 {
            self.utterance.adjust(setting, rounded(((plain - 1.0) * 100.0).clamp(-100.0, 100.0)));
        }
    }
}

fn duration(time: &str) -> Option<i32> {
    let (value, scale) = match time.strip_suffix("ms") {
        Some(ms) => (ms, 1.0),
        None => (time.strip_suffix('s')?, 1000.0),
    };
    let value = number(value).filter(|v| *v >= 0.0)?;
    Some(rounded((value * scale).min(f64::from(Utterance::LONGEST_BREAK))))
}

pub fn parse_ssml(ssml: &str) -> Result<Utterance, SsmlError> {
    Builder { source: ssml, utterance: Utterance::new(), pending: String::new(), open: Vec::new() }.run()
}

#[cfg(test)]
mod tests {
    use super::parse_ssml;
    use crate::utterance::Item;
    use crate::voice::Voice;

    fn items(ssml: &str) -> String {
        let parsed = match parse_ssml(ssml) {
            Ok(u) => u,
            Err(e) => return format!("error: {e}"),
        };
        let list: Vec<String> = parsed
            .items()
            .iter()
            .map(|item| match item {
                Item::Text(t) => format!("text {t}"),
                Item::Mark(m) => format!("mark {m}"),
                Item::Break(b) => format!("break {b}"),
                Item::Spell(s) => format!("spell {s}"),
                Item::Change { setting, value: Some(v) } => format!("set {setting}={v}"),
                Item::Change { setting, value: None } => format!("reset {setting}"),
                Item::Adjust { setting, percent } => format!("adjust {setting}{percent:+}"),
                Item::Push => "push".to_owned(),
                Item::Pop => "pop".to_owned(),
            })
            .collect();
        list.join(" | ")
    }

    #[test]
    fn ssml_text_marks_breaks_and_entities() {
        assert_eq!(items("Просто текст"), "text Просто текст");
        assert_eq!(items("<?xml version=\"1.0\"?><!-- c --><speak xml:lang=\"ru\">Раз<mark name=\"m1\"/>два</speak>"), "text Раз | mark m1 | text два");
        assert_eq!(
            items("<speak>a<break/>b<break time=\"250ms\"/>c<break time=\"1.5s\"/>d<break strength=\"x-weak\"/>e<break time=\"99s\"/></speak>"),
            "text a | break 400 | text b | break 250 | text c | break 1500 | text d | break 100 | text e | break 60000"
        );
        assert_eq!(items("<speak>&lt;a&gt; &amp; &quot;&apos; &#1046;&#x416; &unknown; &#xD800;</speak>"), "text <a> & \"' ЖЖ &unknown; &#xD800;");
        assert_eq!(items("<speak><![CDATA[<b> & c]]></speak>"), "text <b> & c");
        assert_eq!(items("&#+65; &#0; &#x; &#99999999999; &; a&b"), "text &#+65; &#0; &#x; &#99999999999; &; a&b");
    }

    #[test]
    fn ssml_prosody_and_voice_nest_through_push_and_pop() {
        assert_eq!(
            items("<prosody rate=\"fast\" pitch=\"+10%\" volume=\"soft\">a<prosody rate=\"default\">b</prosody></prosody>c"),
            "push | set rate=70 | adjust tune+10 | set volume=40 | text a | push | reset rate | text b | pop | pop | text c"
        );
        assert_eq!(items("<prosody rate=\"150%\" pitch=\"200Hz\" volume=\"+6dB\">a</prosody>"), "push | adjust rate+50 | text a | pop");
        assert_eq!(items("<prosody rate=\"0.5\" volume=\"30\">a</prosody>"), "push | adjust rate-50 | set volume=30 | text a | pop");
        assert_eq!(items("<prosody rate=\".25\" pitch=\"-7.5%\" volume=\"1e3\">a</prosody>"), "push | adjust rate-75 | adjust tune-8 | text a | pop");
        assert_eq!(
            items("<break time=\"0.25s\"/><break time=\"-1s\"/><break time=\"1.s\"/><break time=\".s\"/>"),
            "break 250 | break 400 | break 1000 | break 400"
        );
        let first = Voice::all()[0];
        assert_eq!(
            items(&format!("<voice name=\"{}\">a</voice><voice name=\"nobody\">b</voice>", first.id)),
            format!("push | set voice={} | text a | pop | text b", first.voice.index())
        );
    }

    #[test]
    fn ssml_say_as_sub_paragraphs_and_skipped_elements() {
        assert_eq!(
            items("<say-as interpret-as=\"characters\">abc</say-as> и <say-as interpret-as=\"digits\">125</say-as>"),
            "spell abc | text  и  | push | set numbers=0 | text 125 | pop"
        );
        assert_eq!(items("<sub alias=\"Всемирная организация здравоохранения\">ВОЗ</sub>"), "text Всемирная организация здравоохранения");
        assert_eq!(items("<p><s>Раз.</s><s>Два.</s></p><p>Три.</p>"), "text Раз. | text Два. | break 400 | text Три. | break 400");
        assert_eq!(
            items("<speak><meta name=\"x\" content=\"y\"/><desc>skip</desc><emphasis>a</emphasis><ssml:audio src=\"x\">b</ssml:audio></speak>"),
            "text a | text b"
        );
    }

    #[test]
    fn ssml_errors_name_the_line() {
        assert_eq!(items("<speak>a</p>"), "error: line 1: </p> does not close <speak>");
        assert_eq!(items("<speak>\n<prosody>a</speak>"), "error: line 2: </speak> does not close <prosody>");
        assert_eq!(items("<speak>a"), "error: <speak> is not closed");
        assert_eq!(items("a\n\n<break time=\"1s\""), "error: line 3: a tag is not closed");
        assert_eq!(items("<mark name=x/>"), "error: line 1: malformed tag <mark name=x/>");
        assert_eq!(items("<!-- open"), "error: line 1: <!-- is not closed");
        assert_eq!(items("</speak>"), "error: line 1: </speak> does not close any element");
    }
}
