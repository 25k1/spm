#![forbid(unsafe_code)]

pub const ESCAPE: char = '\u{1b}';

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Index(u16),
    Voice(String),
    Language(String),
    Rate(u32),
    Pitch(u32),
    Volume(u32),
    Silence(u32),
    Force,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    Text(String),
    Command(Command),
}

impl Command {
    const fn key(&self) -> &'static str {
        match self {
            Self::Index(_) => "index",
            Self::Voice(_) => "voice",
            Self::Language(_) => "language",
            Self::Rate(_) => "rate",
            Self::Pitch(_) => "pitch",
            Self::Volume(_) => "volume",
            Self::Silence(_) => "silence",
            Self::Force => "force",
        }
    }

    #[must_use]
    pub fn encode(&self) -> String {
        let value = match self {
            Self::Index(n) => n.to_string(),
            Self::Voice(text) | Self::Language(text) => text.replace(ESCAPE, ""),
            Self::Rate(n) | Self::Pitch(n) | Self::Volume(n) | Self::Silence(n) => n.to_string(),
            Self::Force => String::new(),
        };
        format!("{ESCAPE}{}={value}{ESCAPE}", self.key())
    }

    fn decode(body: &str) -> Option<Self> {
        let (key, value) = body.split_once('=')?;
        let number = || value.parse::<u32>().ok();
        Some(match key {
            "index" => Self::Index(value.parse().ok()?),
            "voice" => Self::Voice(value.to_owned()),
            "language" => Self::Language(value.to_owned()),
            "rate" => Self::Rate(number()?),
            "pitch" => Self::Pitch(number()?),
            "volume" => Self::Volume(number()?),
            "silence" => Self::Silence(number()?),
            "force" => Self::Force,
            _ => return None,
        })
    }
}

#[must_use]
pub fn parse(text: &str) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut pending = String::new();
    let mut rest = text;
    while let Some(start) = rest.find(ESCAPE) {
        pending.push_str(&rest[..start]);
        let after = &rest[start + ESCAPE.len_utf8()..];
        let Some(end) = after.find(ESCAPE) else {
            rest = after;
            break;
        };
        let body = &after[..end];
        rest = &after[end + ESCAPE.len_utf8()..];
        match Command::decode(body) {
            Some(command) => {
                if !pending.is_empty() {
                    pieces.push(Piece::Text(std::mem::take(&mut pending)));
                }
                pieces.push(Piece::Command(command));
            }
            None => log::debug!("unknown command {body:?}"),
        }
    }
    pending.push_str(rest);
    if !pending.is_empty() {
        pieces.push(Piece::Text(pending));
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_round_trip_between_text() {
        let commands = [
            Command::Index(65535),
            Command::Voice("Петрович".into()),
            Command::Language("0x419".into()),
            Command::Rate(100),
            Command::Pitch(0),
            Command::Volume(55),
            Command::Silence(250),
            Command::Force,
        ];
        let text: String = commands.iter().flat_map(|c| ["а".to_owned(), c.encode()]).collect();
        let pieces = parse(&text);
        let expected: Vec<Piece> = commands.iter().flat_map(|c| [Piece::Text("а".into()), Piece::Command(c.clone())]).collect();
        assert_eq!(pieces, expected);
    }

    #[test]
    fn broken_commands_are_dropped_and_text_is_kept() {
        let e = ESCAPE;
        assert_eq!(parse(&format!("раз{e}rate=x{e}два")), [Piece::Text("раздва".into())]);
        assert_eq!(parse(&format!("раз{e}colour=red{e} два")), [Piece::Text("раз два".into())]);
        assert_eq!(parse(&format!("раз{e}index=5")), [Piece::Text("разindex=5".into())]);
        assert_eq!(parse(&format!("{e}index=70000{e}")), []);
        assert_eq!(parse(""), []);
        assert_eq!(Command::Voice(format!("a{e}b")).encode(), format!("{e}voice=ab{e}"));
    }
}
