import init, { Engine, Utterance, settingInfos, version, voices } from "./spm_wasm.js";

const AHEAD = 22050;

let engine = null;
let player = null;
let stream = null;
let current = null;
let sent = 0;
let played = 0;

const ready = (async () => {
	const response = await fetch("speakingmouse.spmres");
	if (!response.ok) {
		throw new Error(`cannot load speakingmouse.spmres: ${response.status} ${response.statusText}`);
	}
	const [, pack] = await Promise.all([init(), response.arrayBuffer()]);
	engine = new Engine(new Uint8Array(pack));
	const list = voices();
	postMessage({ type: "ready", version: version(), voices: list, settings: settingInfos(), presets: list.map((v) => engine.preset(v.index)) });
})().catch((e) => postMessage({ type: "error", message: e.message }));

function utterance({ text, ssml }) {
	return ssml ? Utterance.fromSsml(text) : new Utterance(text);
}

function stop() {
	if (stream !== null) {
		stream.free();
		stream = null;
	}
	current = null;
}

function finish(outcome) {
	stream.free();
	stream = null;
	player.postMessage({ type: "end", id: current, outcome });
	postMessage({ type: "generated", id: current, outcome, samples: sent });
}

function pump() {
	while (stream !== null && sent - played < AHEAD) {
		const event = stream.read();
		if (event === undefined) {
			finish(stream.outcome);
		} else if (event instanceof Int16Array) {
			sent += event.length;
			player.postMessage({ type: "audio", id: current, samples: event }, [event.buffer]);
		} else {
			player.postMessage({ type: "mark", id: current, name: event.name, sample: event.sample });
		}
	}
}

function speak(message) {
	stop();
	let speech = null;
	try {
		speech = utterance(message);
		stream = engine.start(speech, message.settings);
	} catch (e) {
		postMessage({ type: "error", id: message.id, message: e.message });
		player.postMessage({ type: "end", id: message.id, outcome: "failed" });
		return;
	} finally {
		speech?.free();
	}
	current = message.id;
	sent = 0;
	played = 0;
	pump();
}

function render(message) {
	let speech = null;
	try {
		speech = utterance(message);
		const samples = engine.render(speech, message.settings);
		postMessage({ type: "rendered", id: message.id, samples }, [samples.buffer]);
	} catch (e) {
		postMessage({ type: "error", id: message.id, message: e.message });
	} finally {
		speech?.free();
	}
}

onmessage = async ({ data }) => {
	await ready;
	if (engine === null) {
		return;
	}
	if (data.type === "player") {
		player = data.port;
		player.onmessage = ({ data }) => {
			if (data.type === "played" && data.id === current) {
				played = data.played;
				pump();
			}
		};
	} else if (data.type === "speak") {
		speak(data);
	} else if (data.type === "stop") {
		stop();
	} else if (data.type === "render") {
		stop();
		render(data);
	}
};
