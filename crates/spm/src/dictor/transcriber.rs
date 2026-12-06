use super::layout::{REDUCIBLE_VOWELS, WORD_END, WordList};
use super::text_front::{TextFront, far_entry, low16};
use super::workspace::{Address, Checked, SCRATCH_SEGMENT, d};
use crate::cp;

const CONSONANTS: u16 = 0x1468;
const SOFTENABLE: u16 = 0x147d;
const HISSING: u16 = 0x148c;
const SOFT_HISSING: u16 = 0x148f;
const VOICELESS: u16 = 0x1491;
const VOICED: u16 = 0x149b;
const DENTALS: u16 = 0x14a5;
const VELARS: u16 = 0x14aa;
const PLAIN_VOWELS: u16 = 0x14b2;
const IOTATED_VOWELS: u16 = 0x14b7;
const VOWELS: u16 = 0x14bc;

const ENDING_TEMPLATE: u16 = 0x14ad;
const WORD_PADDING: u16 = 0x1685;
const REFLEXIVE_SYA: u16 = 0x1688;
const REFLEXIVE_SYA_END: u16 = 0x168c;
const REFLEXIVE_S: u16 = 0x168f;
const REFLEXIVE_S_END: u16 = 0x1693;
const WORD_END_DEFAULT: u16 = 0x1696;
const LUCHSH: u16 = 0x1699;
const E_FIRST: u16 = 0x169f;
const E_NEXT: u16 = 0x16a1;
const OGO_STRESSED: u16 = 0x16a3;
const OGO: u16 = 0x16a8;
const OGO_INNER_STRESS: u16 = 0x16ad;
const EGO_STRESSED: u16 = 0x16b3;
const EGO: u16 = 0x16b9;
const EGO_INNER_STRESS: u16 = 0x16be;
const EGO_ANYWHERE: u16 = 0x16c4;
const STN: u16 = 0x16c8;
const ZDN: u16 = 0x16cc;
const STL: u16 = 0x16d0;
const RDTS: u16 = 0x16d4;
const RDCH: u16 = 0x16d8;
const LNTS: u16 = 0x16dc;
const VSTV: u16 = 0x16e0;
const GK: u16 = 0x16e5;
const GCH: u16 = 0x16e8;
const CHT: u16 = 0x16eb;
const CHN: u16 = 0x16ee;
const TTS: u16 = 0x16f1;
const DTS: u16 = 0x16f4;
const TCH: u16 = 0x16f7;
const DCH: u16 = 0x16fa;
const TS: u16 = 0x16fd;
const DS: u16 = 0x1700;
const TSYA: u16 = 0x1703;
const TSA: u16 = 0x1707;
const TSYA_INFINITIVE: u16 = 0x170b;
const TSA_INFINITIVE: u16 = 0x1710;
const SCH: u16 = 0x1715;
const ZCH: u16 = 0x1718;
const ZHCH: u16 = 0x171b;
const STCH: u16 = 0x171e;
const SSH: u16 = 0x1722;
const ZSH: u16 = 0x1725;
const ZZH: u16 = 0x1728;
const SZH: u16 = 0x172b;
const SSHCH: u16 = 0x172e;
const ZSHCH: u16 = 0x1731;
const SOFT_SIGN_FIRST: u16 = 0x1734;
const SOFT_SIGN_NEXT: u16 = 0x1736;
const SOFT_MARK_PADDING: u16 = 0x1738;
const IOT_PADDING: u16 = 0x173a;
const SOFT_IOTATION: u16 = 0x173c;
const SOFT_IOTATION_PADDING: u16 = 0x173e;
const HARD_SIGN_TEXT: u16 = 0x1740;
const HISSING_PADDING: u16 = 0x1742;
const DENTAL_PADDING: u16 = 0x1744;
const VELAR_PADDING: u16 = 0x1746;
const STRESSED_VOWEL: u16 = 0x1748;
const GLIDE_START: u16 = 0x174a;
const U_FIRST_PADDING: u16 = 0x17bd;
const U_SECOND_PADDING: u16 = 0x17bf;
const SAMODEL: u16 = 0x23ca;
const TETRAD: u16 = 0x23d4;
const INTERE: u16 = 0x23dc;
const NESESSER: u16 = 0x23e3;

const E_WORDS: u16 = 0x193c;
const E_OFFSETS: u16 = 0x1b94;
const ENDING_E_WORDS: u16 = 0x17ca;
const ENDING_E_OFFSETS: u16 = 0x18ba;
const PREFIX_E_WORDS: u16 = 0x18a6;
const PREFIX_E_OFFSETS: u16 = 0x1928;
const COMPOUND_E_WORDS: u16 = 0x1cc0;
const COMPOUND_E_OFFSETS: u16 = 0x1cd8;
const E_WORD_COUNT: i32 = 0x93;
const ENDING_E_WORD_COUNT: i32 = 0x37;
const E_FIRST_ALTERNATIVE: i32 = 147;
const E_SECOND_ALTERNATIVE: i32 = 148;
const E_FIRST_LETTER_WORD: i32 = 149;
const PREFIX_E_WORD_COUNT: i32 = 5;
const COMPOUND_E_WORD_COUNT: i32 = 6;

const A: u8 = cp!("а")[0];
const VE: u8 = cp!("в")[0];
const ZHE: u8 = cp!("ж")[0];
const I: u8 = cp!("и")[0];
const SHORT_I: u8 = cp!("й")[0];
const EN: u8 = cp!("н")[0];
const O: u8 = cp!("о")[0];
const ER: u8 = cp!("р")[0];
const TE: u8 = cp!("т")[0];
const U: u8 = cp!("у")[0];
const KHA: u8 = cp!("х")[0];
const TSE: u8 = cp!("ц")[0];
const CHE: u8 = cp!("ч")[0];
const SHA: u8 = cp!("ш")[0];
const SHCHA: u8 = cp!("щ")[0];
const HARD_SIGN: u8 = cp!("ъ")[0];
const Y: u8 = cp!("ы")[0];
const SOFT_SIGN: u8 = cp!("ь")[0];
const EH: u8 = cp!("э")[0];

const BOUNDARY: u8 = b'*';
const SOFT: u8 = b'\'';
const DOUBLE_SOFT: u8 = b'"';
const STRESS: u8 = b'+';
const GLIDE: u8 = b'(';
const GEMINATE: u8 = b'^';
const REDUCIBLE_VOWEL_COUNT: i32 = 6;
const VOWEL_OR_SIGN_COUNT: i32 = 8;
const ENDING_SCRATCH: Address = SCRATCH_SEGMENT + 0xe804;

const OGO_EXCEPTIONS: WordList = WordList { count: 0x14c6, entries: 0x14d4 };
const EGO_WORDS: WordList = WordList { count: 0x14c8, entries: 0x14e4 };
const STL_EXCEPTIONS: WordList = WordList { count: 0x14ca, entries: 0x14e8 };
const VSTV_WORDS: WordList = WordList { count: 0x14cc, entries: 0x14f4 };
const CHT_WORDS: WordList = WordList { count: 0x14ce, entries: 0x14fc };
const CHN_WORDS: WordList = WordList { count: 0x14d0, entries: 0x1528 };
const TSYA_EXCEPTIONS: WordList = WordList { count: 0x14d2, entries: 0x1544 };
const O_KEPT: WordList = WordList { count: 0x154c, entries: 0x1552 };
const A_TO_Y: WordList = WordList { count: 0x154e, entries: 0x156a };
const O_SOFTENED: WordList = WordList { count: 0x1550, entries: 0x1582 };

#[derive(Debug, Clone, Copy, Default)]
struct Probe {
    first: bool,
    second: bool,
}

fn at_offset(set: u16, i: i32) -> u16 {
    low16(i64::from(set) + i64::from(i))
}

impl TextFront {
    fn index_in(&self, set: u16, n: i32, c: u8) -> Checked<i32> {
        for i in 0..n {
            if self.ws.data(at_offset(set, i))? == c {
                return Ok(i);
            }
        }
        Ok(-1)
    }

    fn member(&self, set: u16, n: i32, c: u8) -> Checked<bool> {
        Ok(self.index_in(set, n, c)? >= 0)
    }

    fn table(&self, set: u16, i: i32) -> Checked<u8> {
        self.ws.data(at_offset(set, i))
    }

    fn any_in(&self, list: WordList, s: Address) -> Checked<bool> {
        let count = i32::from(self.ws.signed_word(d(list.count))?);
        for i in 0..count {
            if self.ws.find(s, self.ws.far(far_entry(list.entries, i))?)? != 0 {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn softenable_before(&self, a: Address) -> Checked<bool> {
        let c = self.ws.at(a - 1)?;
        Ok(self.member(SOFTENABLE, 15, c)? || self.member(SOFT_HISSING, 2, c)?)
    }

    fn insert_mark(&mut self, a: Address, target: Address, padding: u16, ch: u8) -> Checked<()> {
        let n = self.ws.length(a)?;
        self.ws.append(target, d(padding))?;
        self.ws.move_bytes(a, a + 1, n)?;
        self.ws.set(a, ch)
    }

    fn found(&self, p: Address, text: u16) -> Checked<Address> {
        self.ws.find(p, d(text))
    }

    fn offset(&self, offsets: u16, i: i32, stride: i32, part: i32) -> Checked<i16> {
        self.ws.signed_word(d(low16(i64::from(offsets) + i64::from(stride * i + 2 * part))))
    }

    fn exceptional_e(&mut self, p: Address) -> Checked<bool> {
        let entry = |me: &Self, list: u16, i: i32| me.ws.far(far_entry(list, i));
        if self.found(p, SAMODEL)? != 0 {
            return Ok(false);
        }
        let mut a = self.ws.find(p, entry(self, E_WORDS, E_FIRST_LETTER_WORD)?)?;
        if a != 0 && self.found(p, TETRAD)? == 0 {
            self.ws.set(a + 1, EH)?;
            return Ok(true);
        }
        a = self.ws.find(p, entry(self, E_WORDS, E_FIRST_ALTERNATIVE)?)?;
        if a == 0 {
            a = self.ws.find(p, entry(self, E_WORDS, E_SECOND_ALTERNATIVE)?)?;
        }
        if a != 0 && self.found(p, INTERE)? == 0 {
            self.ws.set(a + 3, EH)?;
            return Ok(true);
        }
        a = self.found(p, NESESSER)?;
        if a != 0 {
            self.ws.set(a + 6, EH)?;
            self.ws.set(a + 3, EH)?;
            self.ws.set(a + 1, EH)?;
            return Ok(true);
        }
        for (list, offsets, count) in [(PREFIX_E_WORDS, PREFIX_E_OFFSETS, PREFIX_E_WORD_COUNT), (COMPOUND_E_WORDS, COMPOUND_E_OFFSETS, COMPOUND_E_WORD_COUNT)] {
            for i in 0..count {
                a = self.ws.find(p, entry(self, list, i)?)?;
                if a == 0 {
                    continue;
                }
                let first = self.offset(offsets, i, 4, 0)?;
                self.ws.set(a + Address::from(first), EH)?;
                let second = first.wrapping_add(self.offset(offsets, i, 4, 1)?);
                self.ws.set(a + Address::from(second), EH)?;
                return Ok(true);
            }
        }
        let mut i = 0;
        let mut found = false;
        a = 0;
        while i < ENDING_E_WORD_COUNT {
            a = self.ws.find(p, entry(self, ENDING_E_WORDS, i)?)?;
            if a != 0 {
                found = true;
                break;
            }
            i += 1;
        }
        if a != 0 && self.ws.at(a + Address::from(self.ws.length(entry(self, ENDING_E_WORDS, i)?)?))? != BOUNDARY {
            found = false;
        }
        if found {
            let o = self.offset(ENDING_E_OFFSETS, i, 2, 0)?;
            self.ws.set(a + Address::from(o), EH)?;
            return Ok(true);
        }
        for i in 0..E_WORD_COUNT {
            a = self.ws.find(p, entry(self, E_WORDS, i)?)?;
            if a != 0 {
                let o = self.offset(E_OFFSETS, i, 2, 0)?;
                self.ws.set(a + Address::from(o), EH)?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn open_word(&mut self, p: Address) -> Checked<u16> {
        self.ws.move_bytes(d(ENDING_TEMPLATE), ENDING_SCRATCH, 5)?;
        let n = self.ws.length(p)?;
        self.ws.append(p, d(WORD_PADDING))?;
        self.ws.move_bytes(p, p + 1, n)?;
        self.ws.set(p, BOUNDARY)?;
        if self.found(p, REFLEXIVE_SYA)? != 0 {
            self.ws.move_bytes(d(REFLEXIVE_SYA_END), ENDING_SCRATCH, 2)?;
        }
        if self.found(p, REFLEXIVE_S)? != 0 {
            self.ws.move_bytes(d(REFLEXIVE_S_END), ENDING_SCRATCH, 2)?;
        }
        if self.found(p, WORD_END)? == 0 {
            self.ws.move_bytes(d(WORD_END_DEFAULT), d(WORD_END), 2)?;
        }
        let word_end_length = self.ws.length(d(WORD_END))?;
        let first = self.ws.at(p + 1)?;
        if [cp!("А")[0], cp!("И")[0], cp!("О")[0], cp!("У")[0], cp!("Ы")[0], cp!("Э")[0]].contains(&first) {
            self.ws.set(p + 1, first + (A - cp!("А")[0]))?;
        }
        Ok(word_end_length)
    }

    fn at_ending(&self, tail: Address, word_end_length: u16) -> Checked<bool> {
        Ok(self.ws.compare_n(tail, d(WORD_END), word_end_length)? == 0 || self.ws.compare_n(tail, ENDING_SCRATCH, 2)? == 0)
    }

    fn find_genitive(&self, p: Address, stressed: u16, plain: u16, inner: u16) -> Checked<(Address, Address, Address)> {
        let mut a = self.found(p, stressed)?;
        let (mut g, mut tail) = (a + 1, a + 4);
        if a == 0 {
            a = self.found(p, plain)?;
            (g, tail) = (a + 1, a + 3);
        }
        if a == 0 {
            a = self.found(p, inner)?;
            (g, tail) = (a + 2, a + 4);
        }
        Ok((a, g, tail))
    }

    fn restore_spelling(&mut self, p: Address, word_end_length: u16) -> Checked<()> {
        let a = self.found(p, LUCHSH)?;
        if a != 0 {
            self.ws.set(a + 3, TE)?;
        }
        let mut a = self.found(p, E_FIRST)?;
        while a != 0 {
            if self.exceptional_e(p + 1)? {
                break;
            }
            a = self.ws.find(a + 1, d(E_NEXT))?;
        }
        let (a, g, tail) = self.find_genitive(p, OGO_STRESSED, OGO, OGO_INNER_STRESS)?;
        if a != 0 && self.at_ending(tail, word_end_length)? && !self.any_in(OGO_EXCEPTIONS, p)? {
            self.ws.set(g, VE)?;
        }
        let (a, g, tail) = self.find_genitive(p, EGO_STRESSED, EGO, EGO_INNER_STRESS)?;
        if a != 0 {
            if self.at_ending(tail, word_end_length)? {
                self.ws.set(g, VE)?;
            } else if self.any_in(EGO_WORDS, p + 1)? {
                let at = self.found(p, EGO_ANYWHERE)? + 1;
                self.ws.set(at, VE)?;
            }
        }
        Ok(())
    }

    fn first_of(&self, p: Address, list: &[u16]) -> Checked<Address> {
        for &s in list {
            let a = self.found(p, s)?;
            if a != 0 {
                return Ok(a);
            }
        }
        Ok(0)
    }

    fn last_of(&self, p: Address, first: u16, second: u16) -> Checked<Address> {
        let a = self.found(p, first)?;
        let b = self.found(p, second)?;
        Ok(if b != 0 { b } else { a })
    }

    fn simplify_clusters(&mut self, p: Address, word_end_length: u16) -> Checked<()> {
        for (text, shift) in [(STN, 2), (ZDN, 2)] {
            let a = self.found(p, text)?;
            if a != 0 {
                self.ws.shift_left(a + shift)?;
            }
        }
        let a = self.found(p, STL)?;
        if a != 0 && !self.any_in(STL_EXCEPTIONS, p + 1)? {
            self.ws.shift_left(a + 2)?;
        }
        for (text, shift) in [(RDTS, 2), (RDCH, 2), (LNTS, 1)] {
            let a = self.found(p, text)?;
            if a != 0 {
                self.ws.shift_left(a + shift)?;
            }
        }
        let a = self.found(p, VSTV)?;
        if a != 0 && self.any_in(VSTV_WORDS, p + 1)? {
            self.ws.shift_left(a + 1)?;
        }
        for text in [GK, GCH] {
            let a = self.found(p, text)?;
            if a != 0 {
                self.ws.set(a, KHA)?;
            }
        }
        let a = self.found(p, CHT)?;
        if a != 0 && self.any_in(CHT_WORDS, p)? {
            self.ws.set(a, SHA)?;
        }
        let a = self.found(p, CHN)?;
        if a != 0 && self.any_in(CHN_WORDS, p + 1)? {
            self.ws.set(a, SHA)?;
        }
        let a = self.last_of(p, TTS, DTS)?;
        if a != 0 {
            self.ws.set(a, TSE)?;
        }
        let a = self.last_of(p, TCH, DCH)?;
        if a != 0 {
            self.ws.set(a, CHE)?;
        }
        let a = self.last_of(p, TS, DS)?;
        if a != 0 && self.member(SOFTENABLE, 15, self.ws.at(a + 2)?)? {
            self.ws.set(a, TSE)?;
            self.ws.shift_left(a + 2)?;
        }
        let ends_word = |me: &Self, tail: Address| -> Checked<bool> { Ok(me.ws.compare_n(tail, d(WORD_END), word_end_length)? == 0) };
        let a = self.found(p, TSYA)?;
        if a != 0 && ends_word(self, a + 3)? {
            self.ws.move_bytes(d(TSA), a, 3)?;
        }
        let a = self.found(p, TSYA_INFINITIVE)?;
        if a != 0 && ends_word(self, a + 4)? && !self.any_in(TSYA_EXCEPTIONS, p + 1)? {
            self.ws.move_bytes(d(TSA_INFINITIVE), a, 4)?;
        }
        let mut a = self.first_of(p, &[SCH, ZCH, ZHCH])?;
        if a != 0 {
            a += 1;
            self.ws.set(a, SHCHA)?;
            self.ws.shift_left(a)?;
        }
        let mut a = self.found(p, STCH)?;
        if a != 0 {
            a += 2;
            self.ws.set(a, SHCHA)?;
            let n = self.ws.length(a)?;
            self.ws.move_bytes(a, a - 2, n)?;
        }
        for (list, letter) in [(&[SSH, ZSH][..], SHA), (&[ZZH, SZH][..], ZHE), (&[SSHCH, ZSHCH][..], SHCHA)] {
            let a = self.first_of(p, list)?;
            if a != 0 {
                self.ws.set(a, letter)?;
            }
        }
        Ok(())
    }

    fn read_soft_signs(&mut self, p: Address, a: &mut Address, probe: &mut Probe) -> Checked<bool> {
        *a = self.found(p, SOFT_SIGN_FIRST)?;
        while *a != 0 {
            let x = *a;
            if self.ws.at(x - 1)? == SHORT_I {
                return Ok(false);
            }
            probe.first = self.softenable_before(x)?;
            if probe.first {
                let soften = self.ws.at(x + 1)? == BOUNDARY || {
                    probe.second = self.member(CONSONANTS, 21, self.ws.at(x + 1)?)?;
                    probe.second
                };
                if soften {
                    self.ws.set(x, SOFT)?;
                }
            } else {
                probe.first = self.member(HISSING, 3, self.ws.at(x - 1)?)?;
                if probe.first {
                    if self.ws.at(x + 1)? == BOUNDARY {
                        self.ws.set(x, BOUNDARY)?;
                    } else {
                        probe.second = self.member(CONSONANTS, 21, self.ws.at(x + 1)?)?;
                        if probe.second {
                            let n = self.ws.length(x + 1)?;
                            self.ws.move_bytes(x + 1, x, n)?;
                        }
                    }
                }
            }
            *a = self.ws.find(x + 1, d(SOFT_SIGN_NEXT))?;
        }
        Ok(true)
    }

    fn read_iotated_vowels(&mut self, p: Address, probe: &mut Probe) -> Checked<()> {
        let mut a = p;
        while self.ws.at(a)? != 0 {
            a += 1;
            let vowel = self.index_in(IOTATED_VOWELS, 5, self.ws.at(a)?)?;
            if vowel < 0 {
                continue;
            }
            let before = self.ws.at(a - 1)?;
            probe.first = self.member(SOFTENABLE, 15, before)?;
            probe.second = self.member(HISSING, 3, before)?;
            if probe.first {
                self.insert_mark(a, a, SOFT_MARK_PADDING, SOFT)?;
                a += 1;
            }
            if !probe.first && !probe.second && vowel != 4 {
                let back = if self.ws.at(a - 1)? == STRESS { 2 } else { 1 };
                let c = self.ws.at(a - back)?;
                probe.first = self.member(VOWELS, 10, c)? || c == BOUNDARY || c == I;
                if probe.first {
                    self.insert_mark(a, a, IOT_PADDING, SHORT_I)?;
                    a += 1;
                }
            }
            let keep = (self.ws.at(a)? == I && !probe.second) || self.ws.at(a - 1)? == SOFT_SIGN || self.ws.at(a - 1)? == HARD_SIGN;
            if !keep {
                let v = self.table(PLAIN_VOWELS, vowel)?;
                self.ws.set(a, v)?;
            }
        }
        Ok(())
    }

    fn read_soft_iotation(&mut self, p: Address, a: &mut Address, probe: &mut Probe) -> Checked<bool> {
        loop {
            *a = self.found(p, SOFT_IOTATION)?;
            if *a == 0 {
                return Ok(true);
            }
            probe.first = self.softenable_before(*a)?;
            probe.second = self.member(HISSING, 3, self.ws.at(*a - 1)?)?;
            if !probe.second && !probe.first {
                return Ok(false);
            }
            let mut candidates = 5;
            if probe.first {
                self.insert_mark(*a, p, SOFT_IOTATION_PADDING, SOFT)?;
                *a += 1;
                candidates = 10;
            }
            let vowel = self.index_in(VOWELS, candidates, self.ws.at(*a + 1)?)?;
            if vowel < 0 {
                return Ok(false);
            }
            if vowel < 4 {
                let v = self.table(PLAIN_VOWELS, vowel)?;
                self.ws.set(*a + 1, v)?;
            }
            self.ws.set(*a, SHORT_I)?;
        }
    }

    fn read_hard_signs(&mut self, p: Address, a: &mut Address, probe: &mut Probe) -> Checked<bool> {
        loop {
            *a = self.found(p, HARD_SIGN_TEXT)?;
            if *a == 0 {
                return Ok(true);
            }
            let vowel = self.index_in(IOTATED_VOWELS, 5, self.ws.at(*a + 1)?)?;
            if (0..4).contains(&vowel) {
                let v = self.table(PLAIN_VOWELS, vowel)?;
                self.ws.set(*a + 1, v)?;
            }
            let before = self.ws.at(*a - 1)?;
            probe.second = self.member(SOFTENABLE, 15, before)? || before == ZHE;
            if !probe.second || vowel < 0 {
                return Ok(false);
            }
            probe.first = self.member(DENTALS, 5, before)? || before == ZHE;
            self.ws.set(*a, SHORT_I)?;
        }
    }

    fn mark_soft_hissing(&mut self, p: Address) -> Checked<()> {
        let mut a = p;
        while self.ws.at(a)? != 0 {
            a += 1;
            let c = self.ws.at(a)?;
            if (c == CHE || c == SHCHA || c == SHORT_I) && self.ws.at(a + 1)? != SOFT {
                a += 1;
                self.insert_mark(a, a, HISSING_PADDING, SOFT)?;
            }
        }
        Ok(())
    }

    fn devoice_final(&mut self, p: Address, probe: &mut Probe) -> Checked<Address> {
        let mut a = p;
        while self.ws.at(a + 1)? != BOUNDARY {
            a += 1;
        }
        *probe = Probe::default();
        let voiced = self.index_in(VOICED, 6, self.ws.at(a)?)?;
        let mut soft_voiced = -1;
        probe.first = voiced >= 0;
        if !probe.first && self.ws.at(a)? == SOFT {
            soft_voiced = self.index_in(VOICED, 6, self.ws.at(a - 1)?)?;
            probe.second = soft_voiced >= 0;
        }
        if probe.first {
            let v = self.table(VOICELESS, voiced)?;
            self.ws.set(a, v)?;
        }
        if probe.second {
            let v = self.table(VOICELESS, soft_voiced)?;
            self.ws.set(a - 1, v)?;
        }
        Ok(a)
    }

    fn step_back(&self, a: &mut Address) -> Checked<()> {
        *a -= 1;
        if self.ws.at(*a)? == SOFT {
            *a -= 1;
        }
        Ok(())
    }

    fn assimilate_voicing(&mut self, mut a: Address, mut probe: Probe, mut resume: bool) -> Checked<()> {
        loop {
            if !resume {
                if self.ws.at(a)? == BOUNDARY {
                    return Ok(());
                }
                if self.ws.at(a)? == SOFT {
                    a -= 1;
                }
                probe.first = self.member(VOICED, 5, self.ws.at(a)?)?;
                if !probe.first {
                    probe.second = self.member(VOICELESS, 10, self.ws.at(a)?)?;
                }
                if probe.first {
                    self.step_back(&mut a)?;
                    let i = self.index_in(VOICELESS, 10, self.ws.at(a)?)?;
                    if i >= 0 {
                        let v = self.table(VOICED, i)?;
                        self.ws.set(a, v)?;
                    }
                }
            }
            resume = false;
            if probe.second {
                loop {
                    self.step_back(&mut a)?;
                    let i = self.index_in(VOICED, 6, self.ws.at(a)?)?;
                    if i < 0 {
                        break;
                    }
                    let v = self.table(VOICELESS, i)?;
                    self.ws.set(a, v)?;
                }
            }
            if !probe.first && !probe.second {
                a -= 1;
            }
        }
    }

    fn spread_softness(&mut self, p: Address, group: u16, n: i32, padding: u16, after_n: bool) -> Checked<()> {
        let mut a = p;
        while self.ws.at(a + 1)? != BOUNDARY {
            a += 1;
        }
        while self.ws.at(a)? != BOUNDARY {
            if self.ws.at(a)? != SOFT {
                a -= 1;
                continue;
            }
            a -= 1;
            let c = self.ws.at(a)?;
            let mut softens = after_n && (c == CHE || c == SHCHA) && self.ws.at(a - 1)? == EN;
            if !softens {
                softens = self.member(group, n, c)?;
            }
            if !softens {
                continue;
            }
            while self.member(group, n, self.ws.at(a - 1)?)? {
                self.insert_mark(a, a, padding, SOFT)?;
                a -= 1;
            }
        }
        Ok(())
    }

    fn assimilate_softness(&mut self, p: Address) -> Checked<()> {
        let mut a = p + 2;
        while self.ws.at(a)? != BOUNDARY {
            if self.ws.at(a - 2)? == self.ws.at(a - 1)? && self.ws.at(a)? == SOFT {
                self.ws.set(a, DOUBLE_SOFT)?;
                self.ws.shift_left(a)?;
            } else {
                a += 1;
            }
        }
        self.spread_softness(p, DENTALS, 5, DENTAL_PADDING, true)?;
        self.spread_softness(p, VELARS, 3, VELAR_PADDING, false)
    }

    fn mark_geminates(&mut self, p: Address) -> Checked<()> {
        let mut a = p;
        while self.ws.at(a + 1)? != BOUNDARY {
            let c = self.ws.at(a)?;
            if !self.ws.contains(d(REDUCIBLE_VOWELS), REDUCIBLE_VOWEL_COUNT, c)? {
                if self.ws.at(a + 1)? == c && c != ER {
                    self.ws.set(a + 1, GEMINATE)?;
                }
                if self.ws.at(a + 2)? == c && self.ws.at(a + 1)? == SOFT && self.ws.at(a + 3)? == SOFT {
                    self.ws.set(a + 3, DOUBLE_SOFT)?;
                    let n = self.ws.length(a + 3)?;
                    self.ws.move_bytes(a + 3, a + 1, n)?;
                }
            }
            a += 1;
        }
        Ok(())
    }

    fn mark_u(&mut self, p: Address, padding: u16, degree: u8) -> Checked<()> {
        let n = self.ws.length(p + 1)?;
        self.ws.append(p, d(padding))?;
        self.ws.move_bytes(p + 1, p + 2, n)?;
        self.ws.set(p + 1, degree)
    }

    fn reduce(&mut self, mode: i32, s: Address, p: Address) -> Checked<()> {
        let back = if self.ws.at(p - 1)? == STRESS { 2 } else { 1 };
        let after_vowel = self.ws.contains(d(REDUCIBLE_VOWELS), VOWEL_OR_SIGN_COUNT, self.ws.at(p - back)?)?;
        let after_consonant = !after_vowel && self.ws.at(p - 1)? != BOUNDARY;
        let before = self.ws.at(p - 1)?;
        let after_soft = before == SOFT || before == DOUBLE_SOFT;
        let c = self.ws.at(p)?;
        if mode == 1 {
            if c == U {
                return self.mark_u(p, U_FIRST_PADDING, b'1');
            }
            if c != O || !self.any_in(O_SOFTENED, s + 1)? {
                self.ws.set(p, if after_soft { SOFT_SIGN } else { HARD_SIGN })?;
            }
            if c == I && self.ws.at(p - 1)? == STRESS {
                self.ws.set(p, SOFT_SIGN)?;
            }
            return Ok(());
        }
        match c {
            O => {
                if self.ws.at(p + 1)? == BOUNDARY && after_vowel {
                } else if after_soft {
                    self.ws.set(p, I)?;
                } else if !self.any_in(O_KEPT, s)? {
                    self.ws.set(p, A)?;
                }
            }
            A => {
                if self.ws.at(p + 1)? == BOUNDARY {
                } else if after_soft {
                    self.ws.set(p, I)?;
                } else if after_consonant && self.any_in(A_TO_Y, s)? {
                    self.ws.set(p, Y)?;
                }
            }
            EH => {
                if self.ws.at(p + 1)? == BOUNDARY {
                } else if after_soft {
                    self.ws.set(p, I)?;
                } else if after_consonant {
                    self.ws.set(p, Y)?;
                }
            }
            U => self.mark_u(p, U_SECOND_PADDING, b'2')?,
            _ => {}
        }
        Ok(())
    }

    fn vowel_in(&self, a: Address, n: i32) -> Checked<bool> {
        self.ws.contains(d(REDUCIBLE_VOWELS), n, self.ws.at(a)?)
    }

    fn before_vowel(&self, a: Address) -> Checked<Address> {
        Ok(a - if self.ws.at(a - 1)? == STRESS { 2 } else { 1 })
    }

    fn reduce_vowels(&mut self, p: Address) -> Checked<()> {
        let mut a = self.found(p, STRESSED_VOWEL)?;
        let pretonic = a - 2;
        a += 1;
        while self.ws.at(a)? != BOUNDARY {
            let reducible = self.vowel_in(a, REDUCIBLE_VOWEL_COUNT)?;
            let follows_vowel = self.vowel_in(self.before_vowel(a)?, VOWEL_OR_SIGN_COUNT)?;
            if reducible {
                let mode = if self.ws.at(a + 1)? != BOUNDARY && !follows_vowel { 1 } else { 2 };
                self.reduce(mode, p, a)?;
            }
            a += 1;
        }
        let mut degree = 2;
        a = pretonic;
        while self.ws.at(a)? != BOUNDARY {
            let reducible = self.vowel_in(a, REDUCIBLE_VOWEL_COUNT)?;
            let follows_vowel = self.vowel_in(self.before_vowel(a)?, REDUCIBLE_VOWEL_COUNT)?;
            if reducible {
                if self.ws.at(a - 1)? == BOUNDARY {
                    self.reduce(2, p, a)?;
                } else {
                    self.reduce(if follows_vowel { 2 } else { degree }, p, a)?;
                    if degree == 2 {
                        degree = 1;
                    }
                }
            }
            a -= 1;
        }
        Ok(())
    }

    fn mark_glides(&mut self, p: Address) -> Checked<()> {
        let mut a = self.found(p, GLIDE_START)?;
        while self.ws.at(a + 1)? != BOUNDARY {
            if self.ws.at(a)? != SHORT_I {
                a += 1;
                continue;
            }
            let mut left = a - 1;
            if matches!(self.ws.at(left)?, STRESS | b'1' | b'2') {
                left -= 1;
            }
            let mut right = a + 1;
            if self.ws.at(right)? == SOFT {
                right += 1;
            }
            if self.vowel_in(left, VOWEL_OR_SIGN_COUNT)? && self.vowel_in(right, VOWEL_OR_SIGN_COUNT)? {
                self.ws.set(a, GLIDE)?;
            } else {
                a += 1;
            }
        }
        Ok(())
    }

    pub(super) fn transcribe(&mut self, p: Address) -> Checked<()> {
        let word_end_length = self.open_word(p)?;
        self.restore_spelling(p, word_end_length)?;
        self.simplify_clusters(p, word_end_length)?;
        let mut probe = Probe::default();
        let mut a = 0;
        let mut spelled = self.read_soft_signs(p, &mut a, &mut probe)?;
        if spelled {
            self.read_iotated_vowels(p, &mut probe)?;
            spelled = self.read_soft_iotation(p, &mut a, &mut probe)? && self.read_hard_signs(p, &mut a, &mut probe)?;
        }
        if spelled {
            self.mark_soft_hissing(p)?;
            a = self.devoice_final(p, &mut probe)?;
            self.assimilate_voicing(a, probe, false)?;
        } else {
            self.failed = true;
            self.assimilate_voicing(a, probe, true)?;
        }
        self.assimilate_softness(p)?;
        self.mark_geminates(p)?;
        self.reduce_vowels(p)?;
        self.mark_glides(p)
    }
}
