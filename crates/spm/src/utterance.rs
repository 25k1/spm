#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Text(String),
    Mark(String),
    Break(i32),
    Spell(String),
    Change { setting: String, value: Option<i32> },
    Adjust { setting: String, percent: i32 },
    Push,
    Pop,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Utterance {
    items: Vec<Item>,
}

impl Utterance {
    pub const LONGEST_BREAK: i32 = 60000;
    pub const LARGEST_ADJUSTMENT: i32 = 100;

    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn from_text(utf8: &str) -> Self {
        let mut u = Self::new();
        u.text(utf8);
        u
    }

    pub fn add(&mut self, item: Item) -> &mut Self {
        self.items.push(item);
        self
    }

    pub fn text(&mut self, utf8: &str) -> &mut Self {
        self.add(Item::Text(utf8.to_owned()))
    }

    pub fn mark(&mut self, name: &str) -> &mut Self {
        self.add(Item::Mark(name.to_owned()))
    }

    pub fn spell(&mut self, utf8: &str) -> &mut Self {
        self.add(Item::Spell(utf8.to_owned()))
    }

    pub fn pause(&mut self, milliseconds: i32) -> &mut Self {
        self.add(Item::Break(milliseconds))
    }

    pub fn set(&mut self, setting: &str, value: i32) -> &mut Self {
        self.add(Item::Change { setting: setting.to_owned(), value: Some(value) })
    }

    pub fn reset(&mut self, setting: &str) -> &mut Self {
        self.add(Item::Change { setting: setting.to_owned(), value: None })
    }

    pub fn adjust(&mut self, setting: &str, percent: i32) -> &mut Self {
        self.add(Item::Adjust { setting: setting.to_owned(), percent })
    }

    pub fn push(&mut self) -> &mut Self {
        self.add(Item::Push)
    }

    pub fn pop(&mut self) -> &mut Self {
        self.add(Item::Pop)
    }

    #[must_use]
    pub fn items(&self) -> &[Item] {
        &self.items
    }
}

impl From<&str> for Utterance {
    fn from(utf8: &str) -> Self {
        Self::from_text(utf8)
    }
}
