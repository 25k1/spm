import { readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { createHash } from "node:crypto";

export const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const pkg = resolve(process.env.SPM_WASM_PKG ?? join(root, "target/wasm/pkg"));

export const spm = await import(pathToFileURL(join(pkg, "spm_wasm.js")).href);
await spm.default({ module_or_path: readFileSync(join(pkg, "spm_wasm_bg.wasm")) });

export const pack = readFileSync(process.env.SPM_TEST_PACK ?? join(root, "data/speakingmouse.spmres"));

export function sha256(samples) {
	return createHash("sha256").update(new Uint8Array(samples.buffer, samples.byteOffset, samples.byteLength)).digest("hex");
}

export function join16(chunks) {
	const out = new Int16Array(chunks.reduce((n, c) => n + c.length, 0));
	let at = 0;
	for (const chunk of chunks) {
		out.set(chunk, at);
		at += chunk.length;
	}
	return out;
}
