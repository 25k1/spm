use super::records::{LEVEL, MELODY_END, MELODY_START, PITCH_SHIFT, Pass, STRESSED, SYLLABLE_END, within};

const HIGH: i32 = 0x12;
const LOW: i32 = 6;
const TOP: i32 = 0xf;
const NEUTRAL: i32 = 12;

pub(super) struct MelodyPlanner<'p, 'a> {
    b: &'p mut Pass<'a>,
    u: i32,
    a: i32,
    p: i32,
    units: i32,
    falls: i32,
    carry: i32,
    prev_level: i32,
    next_level: i32,
    prev: i32,
    next: i32,
}

impl<'p, 'a> MelodyPlanner<'p, 'a> {
    pub(super) fn new(b: &'p mut Pass<'a>) -> Self {
        Self { b, u: 0, a: 0, p: 0, units: 0, falls: 0, carry: 0, prev_level: 0, next_level: 0, prev: 0, next: 0 }
    }

    fn sounding(&self, pos: i32) -> bool {
        within(&self.b.t.sounding, self.b.at(pos))
    }

    fn vowel_at(&self, pos: i32) -> bool {
        self.b.vowel(self.b.at(pos))
    }

    fn last(&self) -> i32 {
        self.b.b.work.get(SYLLABLE_END, self.a)
    }

    fn stressed(&self) -> i32 {
        self.b.b.r.get(STRESSED)
    }

    fn punctuation(&self) -> u8 {
        self.b.b.s.punctuation
    }

    fn level(&self, i: i32) -> i32 {
        self.b.b.work.get(LEVEL, i)
    }

    fn previous_end(&self) -> i32 {
        self.b.b.work.get(MELODY_END, self.u - 1)
    }

    fn step(&self, k: i32) -> i32 {
        self.b.b.r.step(k)
    }

    fn put(&mut self, start: i32, end: i32) {
        self.b.b.work.set(MELODY_START, self.u, start);
        self.b.b.work.set(MELODY_END, self.u, end);
        self.u += 1;
    }

    fn distribute(&mut self, total: i32) {
        self.b.distribute(total, self.units);
    }

    fn skip_silent(&mut self) {
        while !self.sounding(self.p) {
            self.p += 1;
        }
    }

    fn start_syllable(&mut self) {
        self.p = if self.a == 0 { 2 } else { self.b.b.work.get(SYLLABLE_END, self.a - 1) + 1 };
        self.units = 0;
        for q in self.p..=self.last() {
            if self.sounding(q) {
                self.units += 1;
            }
        }
        self.prev_level = if self.a == 0 { 0 } else { self.level(self.a - 1) & 0xffff };
        self.next_level = self.level(self.a + 1);
    }

    fn continue_flat(&mut self, from: i32) {
        let mut q = from + 1;
        while q <= self.last() {
            if self.sounding(q) {
                let e = self.previous_end();
                self.put(e, e);
            }
            q += 1;
        }
    }

    fn continue_stepped(&mut self, from: i32, mut k: i32, sign: i32) {
        let mut q = from + 1;
        while q <= self.last() {
            if self.sounding(q) {
                let s = self.previous_end();
                self.put(s, s + sign * self.step(k));
                k += 1;
            }
            q += 1;
        }
    }

    fn stepped_from_previous(&mut self, sign: i32, reset_falls: bool) {
        let mut k = 0;
        while self.p <= self.last() {
            if self.sounding(self.p) {
                let s = self.previous_end();
                self.put(s, s + sign * self.step(k));
                k += 1;
                if reset_falls {
                    self.falls = 0;
                }
            }
            self.p += 1;
        }
    }

    fn consonants_carry_vowels_to(&mut self, vowel_end: i32, reset_falls: bool) {
        while self.p <= self.last() {
            if self.sounding(self.p) {
                if self.vowel_at(self.p) {
                    let e = self.previous_end();
                    self.put(e, vowel_end);
                } else {
                    self.put(self.carry, self.carry);
                }
                if reset_falls {
                    self.falls = 0;
                }
            }
            self.p += 1;
        }
    }

    fn each_sounding_from_p(&mut self, mut f: impl FnMut(&mut Self, bool)) {
        while self.p <= self.last() {
            if self.sounding(self.p) {
                let vowel = self.vowel_at(self.p);
                f(self, vowel);
            }
            self.p += 1;
        }
    }

    fn each_sounding_after(&mut self, from: i32, mut f: impl FnMut(&mut Self, i32)) {
        let mut q = from;
        while q <= self.last() {
            if self.sounding(q) {
                f(self, q);
            }
            q += 1;
        }
    }

    fn carried_fall(&mut self, start: i32) {
        self.skip_silent();
        if self.falls < 3 {
            self.put(start, start - 1);
            self.falls += 1;
        } else {
            self.put(start, start);
        }
        self.continue_flat(self.p);
    }

    fn rise_from(&mut self, first: i32, total: i32) {
        self.skip_silent();
        self.distribute(total);
        self.put(first, first + self.step(0));
        self.continue_stepped(self.p, 1, 1);
    }

    fn syllable_follows_stress(&self, cx: i32) -> bool {
        if cx > self.stressed() {
            return false;
        }
        let mut dx = cx + 1;
        while self.level(dx) < 3 {
            dx += 1;
        }
        self.stressed() != dx || self.punctuation() != b'<'
    }

    fn single_stress_before(&self, n: i32) -> bool {
        (0..n).filter(|&i| self.level(i) == 3).count() == 1
    }

    fn strong_after(&self, n: i32) -> bool {
        let mut dx = n + 1;
        while self.level(dx) != 0 {
            if self.level(dx) >= 3 {
                return true;
            }
            dx += 1;
        }
        false
    }

    fn phrase_stress_ahead(&self, n: i32) -> bool {
        let mut dx = n + 1;
        let mut found = false;
        while self.level(dx) != 0 {
            if self.level(dx) == 3 || self.level(dx) == 4 {
                found = true;
                break;
            }
            dx += 1;
        }
        found && dx == self.stressed() && self.punctuation() == b'<'
    }

    fn ordinary_context(&self, lv: i32, index: i32, ctx: i32) -> i32 {
        let at_stress = index == self.stressed();
        let p = self.punctuation();
        match lv {
            0 => 0,
            1 | 2 => 1,
            3 if !at_stress => 2,
            3 => match p {
                b'>' => 7,
                b'<' => 8,
                b'-' => 9,
                b'~' => 10,
                _ => ctx,
            },
            4 if !at_stress => 3,
            4 => match p {
                b'>' => 4,
                b'<' => 5,
                b'-' => 6,
                b'~' => 10,
                _ => ctx,
            },
            _ => ctx,
        }
    }

    fn ordinary_unstressed(&mut self) {
        let (e, n) = (self.prev, self.next);
        if e == 0 && ([2, 4, 6, 7, 9, 10].contains(&n) || ([1, 5, 8].contains(&n) && !self.phrase_stress_ahead(self.a))) {
            self.each_sounding_from_p(|m, _| {
                m.put(NEUTRAL, NEUTRAL);
                m.falls = 0;
            });
        } else if e == 0 && [1, 5, 8].contains(&n) && self.phrase_stress_ahead(self.a) {
            self.each_sounding_from_p(|m, vowel| {
                let v = if vowel { HIGH } else { NEUTRAL };
                m.put(v, v);
                m.falls = 0;
            });
        } else if e == 2 && ([4, 6, 7, 9, 10].contains(&n) || (self.syllable_follows_stress(self.a) && n < 3)) {
            self.distribute(if self.single_stress_before(self.a) { 6 } else { 3 });
            self.stepped_from_previous(-1, true);
        } else if e == 1 || (e > 6 && e < 9 && n > 0 && n < 4) || (e > 2 && e < 6 && n < 2) || e == 2 {
            self.skip_silent();
            let s = self.previous_end();
            if s == 9 {
                self.falls = 3;
            }
            if self.falls < 3 {
                self.put(s, s - 1);
                self.falls += 1;
            } else {
                self.put(s, s);
            }
            self.continue_flat(self.p);
        } else {
            self.falls = 0;
            if e == 6 && n < 2 {
                self.consonants_carry_vowels_to(LOW, true);
            } else if e == 9 && n > 0 && n < 4 {
                self.consonants_carry_vowels_to(NEUTRAL, true);
            } else if e == 10 && n < 4 {
                self.distribute(TOP - self.previous_end());
                self.stepped_from_previous(1, true);
            }
        }
    }

    fn stress_falling_phrase(&mut self) -> bool {
        let (e, n) = (self.prev, self.next);
        if e == 0 && n > 0 && n < 4 {
            self.skip_silent();
            if self.vowel_at(self.p) {
                self.put(HIGH, NEUTRAL);
            } else {
                self.put(HIGH, HIGH);
                self.each_sounding_after(self.p + 1, |m, q| {
                    let e = m.previous_end();
                    m.put(e, if m.vowel_at(q) { NEUTRAL } else { e });
                });
            }
            return true;
        }
        if !(1..=2).contains(&e) || !(1..=3).contains(&n) {
            return false;
        }
        self.consonants_carry_vowels_to(NEUTRAL, false);
        true
    }

    fn rising_phrase(&mut self, other_limit: i32) -> bool {
        let (e, n) = (self.prev, self.next);
        if e == 0 && n < 4 {
            self.rise_from(NEUTRAL, 9);
            return true;
        }
        if e < 1 || e > other_limit || n > 3 {
            return false;
        }
        self.distribute(0x15 - self.carry);
        self.stepped_from_previous(1, false);
        true
    }

    fn ordinary_stressed(&mut self) {
        let (e, n) = (self.prev, self.next);
        let p = self.punctuation();
        if self.a == self.stressed() {
            if p == b'<' && self.stress_falling_phrase() {
                return;
            }
            if (p == b'>' || p == b'-') && self.rising_phrase(3) {
                return;
            }
            self.ordinary_final();
            return;
        }
        if (e == 1 && n != 8 && n != 5 && n > 2) || (e == 1 && n > 0 && n < 3 && self.stressed() < self.a) || e == 2 || (e > 6 && e < 9 && n > 0 && n < 4) {
            self.carried_fall(self.carry);
            return;
        }
        self.falls = 0;
        if e == 0 && [1, 2, 5, 8].contains(&n) {
            self.rise_from(NEUTRAL, 6);
        } else if e == 0 && [4, 6, 7, 9].contains(&n) {
            self.each_sounding_from_p(|m, _| m.put(NEUTRAL, NEUTRAL));
        } else if e == 1 && (n == 5 || n == 8 || (n < 3 && self.a < self.stressed())) {
            self.distribute(if self.single_stress_before(self.a + 1) { 6 } else { 3 });
            self.stepped_from_previous(1, false);
        } else if e == 9 && n < 4 && n > 0 {
            self.consonants_carry_vowels_to(NEUTRAL, false);
        } else if e == 10 && n <= 2 {
            self.distribute(TOP - self.previous_end());
            self.stepped_from_previous(1, true);
        } else {
            self.ordinary_final();
        }
    }

    fn final_at_stress(&mut self) {
        let (e, n) = (self.prev, self.next);
        let p = self.punctuation();
        if p == b'<' {
            if e == 0 && n < 2 {
                let first = self.p;
                self.each_sounding_after(first, |m, q| {
                    if m.vowel_at(q) {
                        let s = if q == first { NEUTRAL } else { m.previous_end() };
                        m.put(s, LOW);
                    } else {
                        m.put(NEUTRAL, NEUTRAL);
                    }
                });
                return;
            }
            if (1..=2).contains(&e) && n <= 1 {
                self.distribute(self.carry - 6);
                self.stepped_from_previous(-1, false);
                return;
            }
        }
        if (p == b'>' || p == b'-') && self.rising_phrase(3) {
            return;
        }
        if p != b'~' {
            return;
        }
        let (before, after) = (self.prev_level, self.next_level);
        if before == 0 && after > 0 {
            self.each_sounding_from_p(|m, vowel| {
                if vowel {
                    m.put(NEUTRAL, LOW);
                    m.falls = 0;
                } else {
                    m.put(NEUTRAL, NEUTRAL);
                }
            });
        } else if (1..=3).contains(&before) && after >= 1 {
            self.each_sounding_from_p(|m, vowel| {
                if vowel {
                    let s = m.previous_end();
                    m.put(s, s - 6);
                    m.falls = 0;
                } else {
                    m.put(m.carry, m.carry);
                }
            });
        } else if (1..=3).contains(&before) && after == 0 {
            self.each_sounding_from_p(|m, vowel| {
                let s = m.previous_end();
                if vowel {
                    m.put(s - 6, TOP);
                    m.falls = 0;
                } else {
                    m.put(s, s);
                }
            });
        } else if before == 0 && after == 0 {
            self.each_sounding_from_p(|m, vowel| {
                if vowel {
                    m.put(LOW, TOP);
                    m.falls = 0;
                } else {
                    m.put(NEUTRAL, NEUTRAL);
                }
            });
        }
    }

    fn ordinary_final(&mut self) {
        let (e, n) = (self.prev, self.next);
        let p = self.punctuation();
        if self.a == self.stressed() {
            self.final_at_stress();
            return;
        }
        let soft_head = (1..=2).contains(&e) && n <= 1;
        let rising = p == b'>' || p == b'~';
        if (!soft_head || rising) && (!(8..=9).contains(&e) || n > 1) {
            if (!soft_head || !rising) && (e != 7 || n > 1) {
                if e == 10 && n < 2 {
                    self.distribute(TOP - self.previous_end());
                    self.stepped_from_previous(1, true);
                }
            } else {
                self.skip_silent();
                self.put(self.carry, self.carry - 1);
                self.continue_flat(self.p);
            }
            return;
        }
        self.each_sounding_from_p(|m, vowel| {
            if vowel {
                let s = m.previous_end();
                m.put(s, LOW);
            } else {
                m.put(m.carry, m.carry);
            }
            m.falls = 0;
        });
    }

    fn ordinary(&mut self) {
        self.a = 0;
        while self.level(self.a) != 0 {
            self.start_syllable();
            self.prev = self.ordinary_context(self.prev_level, self.a - 1, self.prev);
            self.next = self.ordinary_context(self.next_level, self.a + 1, self.next);
            self.carry = if self.u > 0 { self.previous_end() } else { NEUTRAL };
            let level = self.level(self.a);
            if level == 4 || (level == 3 && self.stressed() == self.a) {
                self.falls = 0;
            }
            match level & 0xffff {
                1 | 2 => self.ordinary_unstressed(),
                3 => self.ordinary_stressed(),
                4 => self.ordinary_final(),
                _ => {}
            }
            self.a += 1;
        }
        self.trailing();
    }

    fn question_context(&self, lv: i32, index: i32, ctx: i32) -> i32 {
        let at_stress = index == self.stressed();
        match lv {
            0 => 0,
            1 | 2 => 1,
            3 => {
                if at_stress {
                    3
                } else {
                    1
                }
            }
            4 => {
                if at_stress {
                    4
                } else {
                    2
                }
            }
            _ => ctx,
        }
    }

    fn falling_tail(&mut self) {
        while self.p <= self.last() {
            if self.sounding(self.p) {
                let e = self.previous_end();
                self.put(e, if self.vowel_at(self.p) { LOW } else { e });
            }
            self.p += 1;
        }
    }

    fn question_one(&mut self) {
        while self.level(self.a) != 0 {
            self.start_syllable();
            self.prev = self.question_context(self.prev_level, self.a - 1, self.prev);
            self.next = self.question_context(self.next_level, self.a + 1, self.next);
            let (e, n) = (self.prev, self.next);
            let mut carry = if self.u > 0 { self.previous_end() } else { NEUTRAL };
            if self.stressed() == self.a {
                carry = if self.a == 0 { NEUTRAL } else { self.previous_end() };
                self.skip_silent();
                self.distribute(0x18 - carry);
                self.put(carry, carry + self.step(0));
                self.continue_stepped(self.p, 1, 1);
            }
            if self.a == self.stressed() || self.level(self.a) > 3 {
                self.falls = 0;
            } else {
                if (e == 0 && n != 0 && n != 2) || (e == 1 && n > 2) || (e == 1 && n > 0 && n < 3 && self.a < self.stressed()) {
                    self.each_sounding_after(self.p, |m, q| {
                        if m.vowel_at(q) {
                            let s = if m.u == 0 { NEUTRAL } else { m.previous_end() + 1 };
                            m.put(s, s);
                        } else {
                            m.put(NEUTRAL, NEUTRAL);
                        }
                    });
                    self.falls = 0;
                }
                if (e == 2 && n < 2) || (e == 1 && n == 0) || (e == 1 && n > 0 && n < 3 && self.stressed() < self.a) {
                    self.carried_fall(carry);
                }
                let mut target = 0;
                if e == 3 && n > 0 && n < 3 {
                    target = NEUTRAL;
                }
                if e == 4 && n < 2 {
                    target = LOW;
                }
                if target != 0 {
                    self.skip_silent();
                    if self.vowel_at(self.p) {
                        let s = self.previous_end();
                        self.put(s, target);
                    } else {
                        self.put(carry, carry - 1);
                        self.each_sounding_after(self.p + 1, |m, q| {
                            let s = m.previous_end();
                            m.put(s, if m.vowel_at(q) { target } else { s });
                        });
                    }
                    self.falls = 0;
                }
            }
            if self.a != self.stressed() && self.level(self.a) == 4 {
                self.falling_tail();
            }
            self.a += 1;
        }
        self.trailing();
    }

    #[expect(clippy::many_single_char_names)]
    fn question_two(&mut self) {
        while self.level(self.a) != 0 {
            self.start_syllable();
            let a = self.a;
            let e = if a == 0 {
                0
            } else if a - 1 == self.stressed() {
                2
            } else {
                1
            };
            let n = if self.level(a + 1) == 0 {
                0
            } else if a + 1 == self.stressed() {
                2
            } else {
                1
            };
            let carry = if self.u > 0 { self.previous_end() } else { NEUTRAL };
            if self.stressed() == a {
                let end = if a == 0 { self.b.b.work.get(SYLLABLE_END, 0) } else { self.last() };
                let mut q = self.p;
                while q <= end {
                    if self.sounding(q) {
                        if self.vowel_at(q) {
                            self.put(HIGH, TOP);
                        } else if a == 0 {
                            self.put(NEUTRAL, NEUTRAL);
                        } else {
                            let s = self.previous_end();
                            self.put(s, s);
                        }
                    }
                    q += 1;
                }
            }
            if a == self.stressed() || self.level(a) > 3 {
                self.falls = 0;
            } else {
                if (e == 0 && n == 1) || (e == 1 && n == 1 && a < self.stressed()) {
                    self.each_sounding_after(self.p, |m, _| m.put(NEUTRAL, NEUTRAL));
                }
                if e < 2 && n == 2 {
                    self.rise_from(NEUTRAL, 6);
                }
                if (e == 1 && n == 0) || (e == 1 && n == 1 && self.stressed() < a) {
                    self.carried_fall(carry);
                } else {
                    self.falls = 0;
                }
                if (e == 2 && n == 0) || (e == 2 && n == 1 && !self.strong_after(a)) {
                    self.skip_silent();
                    self.distribute(9);
                    let mut k = 0;
                    self.each_sounding_after(self.p, |m, _| {
                        let s = m.previous_end();
                        m.put(s, s - m.step(k));
                        k += 1;
                    });
                }
                if e == 2 && n == 1 && self.strong_after(a) {
                    self.skip_silent();
                    self.put(carry, NEUTRAL);
                    self.each_sounding_after(self.p + 1, |m, _| m.put(NEUTRAL, NEUTRAL));
                }
            }
            if a != self.stressed() && self.level(a) == 4 {
                if a - 1 == self.stressed() {
                    self.distribute(9);
                    self.stepped_from_previous(-1, false);
                } else {
                    self.falling_tail();
                }
            }
            self.a += 1;
        }
        self.trailing();
    }

    fn trailing(&mut self) {
        let carry = self.previous_end();
        let mut q = self.b.b.work.get(SYLLABLE_END, self.a - 1) + 1;
        while self.b.at(q) != b' ' {
            if self.sounding(q) {
                self.put(carry, carry);
            }
            q += 1;
        }
    }

    fn shift(&mut self) {
        let delta = self.b.b.r.get(PITCH_SHIFT);
        for i in 0..self.u {
            for region in [MELODY_START, MELODY_END] {
                let v = self.b.b.work.get(region, i) + delta;
                self.b.b.work.set(region, i, v.max(0));
            }
        }
    }

    pub(super) fn run(mut self) {
        let p = self.punctuation();
        if p != b'1' && p != b'2' {
            self.ordinary();
        }
        self.a = 0;
        if p == b'1' {
            self.question_one();
        }
        if p == b'2' {
            self.question_two();
        }
        self.shift();
    }
}
