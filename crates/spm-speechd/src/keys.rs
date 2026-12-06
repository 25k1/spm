use spm::Item;

const NAMES: [(&str, &str); 36] = [
    (" ", "пробел"),
    ("space", "пробел"),
    ("underscore", "подчёркивание"),
    ("double-quote", "кавычка"),
    ("alt", "альт"),
    ("control", "контрол"),
    ("hyper", "хайпер"),
    ("meta", "мета"),
    ("shift", "шифт"),
    ("super", "супер"),
    ("backspace", "бэкспейс"),
    ("break", "брейк"),
    ("delete", "удалить"),
    ("down", "вниз"),
    ("end", "конец"),
    ("enter", "ввод"),
    ("return", "ввод"),
    ("escape", "эскейп"),
    ("home", "хоум"),
    ("insert", "вставка"),
    ("left", "влево"),
    ("right", "вправо"),
    ("up", "вверх"),
    ("menu", "меню"),
    ("next", "страница вниз"),
    ("prior", "страница вверх"),
    ("num-lock", "нам лок"),
    ("scroll-lock", "скролл лок"),
    ("caps-lock", "капс лок"),
    ("pause", "пауза"),
    ("print", "принт скрин"),
    ("tab", "таб"),
    ("window", "виндоус"),
    ("kp-enter", "цифровой ввод"),
    ("kp-delete", "цифровой удалить"),
    ("kp-insert", "цифровой вставка"),
];

fn part(name: &str) -> Vec<Item> {
    if let Some((_, spoken)) = NAMES.iter().find(|(key, _)| *key == name) {
        return vec![Item::Text((*spoken).to_owned())];
    }
    if let Some(number) = name.strip_prefix('f').filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())) {
        return vec![Item::Text(format!("эф {number}"))];
    }
    if let Some(key) = name.strip_prefix("kp-") {
        let mut items = vec![Item::Text("цифровой".to_owned())];
        items.extend(part(key));
        return items;
    }
    if name.chars().count() == 1 { vec![Item::Spell(name.to_owned())] } else { vec![Item::Text(name.to_owned())] }
}

#[must_use]
pub fn spoken(key: &str) -> Vec<Item> {
    if key == " " || key == "_" || key.chars().count() == 1 {
        return part(key);
    }
    key.split('_').filter(|p| !p.is_empty()).flat_map(part).collect()
}
