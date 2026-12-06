import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { spm, pack, root, sha256 } from "./common.mjs";

test("every row of the audio goldens passes in WebAssembly", () => {
	const rows = readFileSync(join(root, "tests/golden/audio.tsv"), "utf8").trimEnd().split("\n").slice(1);
	const corpora = new Map();
	const corpus = (name) => {
		if (!corpora.has(name)) {
			const lines = readFileSync(join(root, "tests/corpus", name), "utf8").split("\n");
			corpora.set(name, lines.filter((l) => l.length > 0).map((l) => JSON.parse(l.replace(/\r$/, ""))));
		}
		return corpora.get(name);
	};
	let engine = null;
	let group = "";
	const built = new Set(spm.voices().map((v) => v.id));
	let passed = 0;
	let skipped = 0;
	const failures = [];
	for (const row of rows) {
		const [name, line, voice, params, cancel, mode, check, samples, digest] = row.split("\t");
		if (!built.has(voice)) {
			skipped++;
			continue;
		}
		const key = [name, voice, params, cancel, mode].join("|");
		if (engine === null || key !== group || mode === "fresh") {
			engine?.free();
			engine = new spm.Engine(pack);
			group = key;
		}
		const settings = { voice };
		if (params !== "-") {
			for (const p of params.split(",")) {
				const [k, v] = p.split("=");
				settings[k] = Number(v);
			}
		}
		const utterance = new spm.Utterance(corpus(name)[Number(line)]);
		if (cancel !== "-") {
			let n = 0;
			engine.speak(utterance, settings, (chunk) => (n += chunk.length) < Number(cancel));
		}
		let completed = false;
		const chunks = [];
		completed = engine.speak(utterance, settings, (chunk) => chunks.push(chunk) > 0);
		utterance.free();
		const out = new Int16Array(chunks.reduce((n, c) => n + c.length, 0));
		chunks.reduce((at, c) => (out.set(c, at), at + c.length), 0);
		const exact = String(out.length) === samples && sha256(out) === digest;
		if (completed && (check === "completes" || exact)) {
			passed++;
		} else {
			failures.push(`${name}:${line} ${voice} ${params}: ${out.length} samples, expected ${samples}`);
		}
	}
	engine?.free();
	assert.deepEqual(failures.slice(0, 10), []);
	assert.equal(passed + skipped, 880);
	assert.equal(skipped === 0, built.has("dictor"));
	assert.ok(passed > 0);
});
