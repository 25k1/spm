import { describe, test, before, after } from "node:test";
import assert from "node:assert/strict";
import { spm, pack, join16 } from "./common.mjs";

const { Engine, Utterance, Dictionary } = spm;

function last() {
	return spm.voices().at(-1);
}

function settingError(pattern) {
	return (e) => e instanceof Error && e.name === "SettingError" && pattern.test(e.message);
}

function engineError(pattern) {
	return (e) => e instanceof Error && e.name === "Error" && pattern.test(e.message);
}

function speakAll(engine, utterance, settings) {
	const chunks = [];
	const marks = [];
	let delivered = 0;
	const completed = engine.speak(
		utterance,
		settings,
		(chunk) => {
			chunks.push(chunk);
			delivered += chunk.length;
		},
		(name, sample) => marks.push({ name, sample, delivered }),
	);
	return { completed, samples: join16(chunks), marks };
}

function readAll(stream) {
	const chunks = [];
	const marks = [];
	for (let event = stream.read(); event !== undefined; event = stream.read()) {
		if (event instanceof Int16Array) {
			chunks.push(event);
		} else {
			marks.push(event);
		}
	}
	return { samples: join16(chunks), marks };
}

describe("module", () => {
	test("voices, settings and version", () => {
		const voices = spm.voices();
		assert.deepEqual(voices.map((v) => v.index), [...voices.keys()]);
		assert.deepEqual(voices[9], { index: 9, id: "captain", name: "Капитан" });
		if (voices.length === 11) {
			assert.deepEqual(voices[10], { index: 10, id: "dictor", name: "Диктор" });
		} else {
			assert.equal(voices.length, 10);
		}
		const infos = spm.settingInfos();
		const names = infos.map((i) => i.name);
		assert.equal(new Set(names).size, names.length);
		const voice = infos.find((i) => i.name === "voice");
		assert.deepEqual([voice.kind, voice.minimum, voice.maximum, voice.default], ["voice", 0, voices.length - 1, 2]);
		assert.equal(infos.find((i) => i.name === "rate").default, null);
		assert.equal(infos.find((i) => i.name === "stress").kind, "boolean");
		assert.equal(spm.version(), "0.1.0");
		assert.equal(spm.sampleRate(), 22050);
	});

	test("utterances and dictionaries stand alone", () => {
		const utterance = new Utterance("Раз.");
		utterance.mark("m");
		utterance.pause(100);
		utterance.set("voice", last().id);
		utterance.reset("voice");
		utterance.push();
		utterance.adjust("speed", 50);
		utterance.pop();
		utterance.spell("abc");
		assert.equal(utterance.length, 9);
		assert.equal(new Utterance().length, 0);
		const dictionary = new Dictionary("кот=кошка\nre:(\\d+) руб=$1 рублей");
		assert.equal(dictionary.length, 2);
		assert.equal(dictionary.apply("Кот стоит 5 руб"), "кошка стоит 5 рублей");
	});

	test("errors carry the engine message", () => {
		const utterance = new Utterance();
		assert.throws(() => utterance.set("pitch", 1), settingError(/^unknown setting pitch$/));
		assert.throws(() => utterance.pause(60001), settingError(/^a break of 60001 ms is outside 0..60000$/));
		assert.throws(() => utterance.adjust("speed", 101), settingError(/^an adjustment of speed by 101% is outside -100..100$/));
		assert.throws(() => utterance.adjust("voice", 1), settingError(/^setting voice is not a number/));
		assert.throws(() => utterance.set("speed", 15), settingError(/^setting speed is 15, outside 0..14$/));
		assert.throws(() => utterance.set("voice", "nobody"), settingError(/^unknown voice "nobody"$/));
		assert.equal(utterance.length, 0);
		assert.throws(() => Utterance.fromSsml("<speak>"), engineError(/^<speak> is not closed$/));
		assert.throws(() => new Dictionary("x"), engineError(/^line 1: expected word=replacement$/));
		assert.throws(() => new Engine(new Uint8Array(10)), engineError(/./));
	});
});

describe("engine", () => {
	let engine;
	before(() => {
		engine = new Engine(pack);
	});
	after(() => engine.free());

	test("render and settings", () => {
		const text = new Utterance("Проверка связи.");
		const plain = engine.render(text, { fresh: true });
		assert.ok(plain.length > 0);
		assert.deepEqual(engine.render(text, { fresh: true, volume: 100, rate: null }), plain);
		assert.deepEqual(engine.render(text, { fresh: true, voice: 2 }), plain);
		assert.equal(engine.render(text, { fresh: true, volume: 50 }).length, plain.length);
		assert.deepEqual(engine.render(text, { fresh: true, voice: "Мышь" }), engine.render(text, { fresh: true, voice: "mouse" }));
		assert.deepEqual(engine.render(text, { fresh: true, stress: false }), engine.render(text, { fresh: true, stress: 0 }));
		const rejected = [
			[{ pitch: 1 }, /^unknown setting pitch$/],
			[{ rate: 101 }, /^setting rate is 101, outside 0..100$/],
			[{ rate: 70.5 }, /^setting rate takes an integer, not /],
			[{ rate: "70" }, /^setting rate takes an integer, not /],
			[{ rate: true }, /^setting rate takes an integer, not /],
			[{ stress: "yes" }, /^setting stress takes a boolean or an integer, not /],
			[{ voice: 11 }, /^unknown voice /],
			[{ voice: true }, /^unknown voice /],
			[{ rate: 2 ** 40 }, /^setting rate is \d+, outside 0..100$/],
		];
		for (const [settings, pattern] of rejected) {
			assert.throws(() => engine.render(text, settings), settingError(pattern), JSON.stringify(settings));
		}
		assert.throws(() => engine.render(text, "rate=70"), settingError(/^settings must be an object$/));
		assert.throws(() => engine.render("Привет.", {}), /./);
	});

	test("marks arrive at the sample where they stand", () => {
		const utterance = new Utterance();
		utterance.mark("start");
		utterance.text("Раз.");
		utterance.pause(100);
		utterance.set("voice", last().id);
		utterance.text("Два.");
		utterance.mark("end");
		const { completed, samples, marks } = speakAll(engine, utterance);
		assert.ok(completed);
		assert.deepEqual(
			marks.map((m) => m.name),
			["start", "end"],
		);
		for (const m of marks) {
			assert.equal(m.sample, m.delivered);
		}
		assert.ok(marks[1].sample <= samples.length);
		const trimmed = new Utterance("Раз.");
		trimmed.set("trim", 0);
		assert.throws(() => engine.render(trimmed), engineError(/trim/));
	});

	test("a callback can stop speech, and its errors propagate", () => {
		const text = new Utterance("Раз два три четыре пять. Шесть семь восемь девять десять.");
		let calls = 0;
		assert.equal(
			engine.speak(text, {}, () => {
				calls++;
				return false;
			}),
			false,
		);
		assert.equal(calls, 1);
		calls = 0;
		assert.equal(
			engine.speak(text, {}, () => {
				calls++;
				engine.stop();
			}),
			false,
		);
		assert.equal(calls, 1);
		assert.throws(
			() =>
				engine.speak(text, {}, () => {
					throw new RangeError("boom");
				}),
			RangeError,
		);
		const marked = new Utterance();
		marked.mark("m");
		marked.text("Раз.");
		assert.throws(
			() =>
				engine.speak(marked, {}, null, () => {
					throw new TypeError("mark");
				}),
			TypeError,
		);
		assert.ok(engine.speak(text, {}));
	});

	test("a callback cannot re-enter the engine", () => {
		const text = new Utterance("Раз.");
		let failure = null;
		engine.speak(text, {}, () => {
			try {
				engine.render(text);
			} catch (e) {
				failure = e;
			}
		});
		assert.match(failure.message, /^the engine is busy speaking$/);
		assert.throws(
			() =>
				engine.speak(text, {}, () => {
					engine.start(text);
				}),
			engineError(/busy/),
		);
		assert.ok(engine.render(text).length > 0);
	});

	test("stress and presets", () => {
		assert.equal(engine.stress("молоко"), "молоко'");
		const preset = engine.preset(last().id);
		assert.equal(preset.melody, null);
		assert.ok(preset.speed >= 0 && preset.speed <= 9);
		assert.deepEqual(engine.preset(last().index), preset);
		assert.equal(typeof engine.preset("mouse").melody, "number");
		assert.throws(() => engine.preset("nobody"), settingError(/^unknown voice/));
	});

	test("log messages reach the handler", () => {
		const messages = [];
		spm.setLog((level, message) => messages.push([level, message]), "debug");
		try {
			engine.render(new Utterance("Раз."));
			assert.ok(messages.some(([l, m]) => l === "debug" && m === "utterance of 1 items"));
			const trimmed = new Utterance("Раз.");
			trimmed.set("trim", 0);
			assert.throws(() => engine.render(trimmed));
			assert.equal(messages.at(-1)[0], "warning");
			assert.match(messages.at(-1)[1], /trim/);
			spm.setLog((level, message) => messages.push([level, message]), "error");
			const count = messages.length;
			engine.render(new Utterance("Раз."));
			assert.equal(messages.length, count);
			assert.throws(() => spm.setLog(() => {}, "loud"), engineError(/^unknown log level "loud"$/));
		} finally {
			spm.setLog(null);
		}
		const count = messages.length;
		engine.render(new Utterance("Раз."));
		assert.equal(messages.length, count);
	});

	test("reset state", () => {
		const first = new Utterance("Мама мыла раму.");
		const second = new Utterance("Раз два.");
		engine.resetState();
		const alone = engine.render(second);
		engine.render(first);
		engine.resetState();
		assert.deepEqual(engine.render(second), alone);
		engine.render(first);
		assert.deepEqual(engine.render(second, { fresh: true }), alone);
	});

	test("dictionaries", () => {
		const expected = engine.render(new Utterance("Привет."), { fresh: true });
		engine.addDictionary(new Dictionary("пока=привет\nre:x=y"));
		try {
			assert.deepEqual(engine.render(new Utterance("Пока."), { fresh: true }), expected);
		} finally {
			engine.clearDictionaries();
		}
		assert.notDeepEqual(engine.render(new Utterance("Пока."), { fresh: true }), expected);
	});

	test("ssml", () => {
		const plain = new Utterance("Раз.");
		plain.mark("m");
		plain.text(" Два.");
		const marked = Utterance.fromSsml('<speak>Раз.<prosody rate="x-fast" volume="+50%"><mark name="m"/></prosody> Два.</speak>');
		assert.deepEqual(engine.render(marked, { fresh: true }), engine.render(plain, { fresh: true }));
	});

	test("a stream gives the same audio and marks as speak", () => {
		const utterance = Utterance.fromSsml('<speak>Раз два три. <mark name="m"/>Четыре пять.</speak>');
		const spoken = speakAll(engine, utterance, { fresh: true, voice: last().id });
		const stream = engine.start(utterance, { fresh: true, voice: last().id });
		assert.equal(stream.outcome, undefined);
		assert.throws(() => engine.render(utterance), engineError(/^the engine is streaming; finish or close the stream first$/));
		assert.throws(() => engine.start(utterance), engineError(/streaming/));
		assert.deepEqual(engine.preset(last().id), engine.preset(last().index));
		const streamed = readAll(stream);
		assert.equal(stream.outcome, "completed");
		assert.equal(stream.read(), undefined);
		assert.deepEqual(streamed.samples, spoken.samples);
		assert.deepEqual(
			streamed.marks,
			spoken.marks.map(({ name, sample }) => ({ name, sample })),
		);
		assert.equal(streamed.marks.length, 1);
		assert.ok(engine.render(utterance).length > 0);
		stream.free();
	});

	test("an abandoned stream gives the engine back", () => {
		const text = new Utterance("Мама мыла раму, а папа читал газету.");
		const stream = engine.start(text);
		assert.ok(stream.read() instanceof Int16Array);
		stream.close();
		assert.equal(stream.outcome, "stopped");
		assert.equal(stream.read(), undefined);
		assert.ok(engine.render(text).length > 0);
		engine.start(text).free();
		assert.ok(engine.render(text).length > 0);
		const broken = new Utterance("Раз.");
		broken.pop();
		assert.throws(() => engine.start(broken), engineError(/pop without a matching push/));
		assert.ok(engine.render(text).length > 0);
	});

	test("stop ends a stream", () => {
		const stream = engine.start(new Utterance("Раз два три четыре пять. Шесть семь восемь девять десять."));
		assert.ok(stream.read() instanceof Int16Array);
		engine.stop();
		assert.equal(stream.read(), undefined);
		assert.equal(stream.outcome, "stopped");
		assert.ok(engine.render(new Utterance("Раз.")).length > 0);
	});

	test("a closed engine", () => {
		const closing = new Engine(pack);
		const stream = closing.start(new Utterance("Раз два три четыре пять."));
		closing.close();
		assert.equal(stream.read(), undefined);
		assert.throws(() => closing.render(new Utterance("Раз.")), engineError(/closed/));
		assert.throws(() => closing.start(new Utterance("Раз.")), engineError(/closed/));
		closing.free();
	});
});
