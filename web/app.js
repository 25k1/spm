const SAMPLE_RATE = 22050;
const SSML_EXAMPLE = '<speak>Раз, два, три. <mark name="четыре"/>Четыре, <prosody rate="fast" pitch="high">пять</prosody>. <break time="500ms"/><voice name="mouse"><mark name="зайчик"/>Вышел зайчик погулять.</voice></speak>';

const $ = (id) => document.getElementById(id);
const worker = new Worker("worker.js", { type: "module" });
const controls = new Map();
let catalog = [];
let presets = [];
let context = null;
let player = null;
let nextId = 0;
let speaking = null;
let startedAt = 0;
let firstSound = 0;
let download = null;

function status(text) {
	$("status").textContent = text;
}

function settings() {
	const values = { voice: Number($("voice").value) };
	for (const info of catalog) {
		const control = controls.get(info.name);
		if (control === undefined) {
			continue;
		}
		if (info.kind === "boolean") {
			values[info.name] = control.input.checked;
		} else if (control.auto === null || !control.auto.checked) {
			values[info.name] = Number(control.input.value);
		}
	}
	return values;
}

function showValue(info) {
	const control = controls.get(info.name);
	if (info.kind === "boolean") {
		return;
	}
	const preset = presets[Number($("voice").value)] ?? {};
	const automatic = control.auto?.checked;
	control.input.disabled = automatic === true;
	if (automatic && preset[info.name] != null) {
		control.input.value = preset[info.name];
	}
	control.output.value = automatic ? `auto (${preset[info.name] ?? "voice"})` : control.input.value;
}

function restoreDefaults() {
	for (const info of catalog) {
		const control = controls.get(info.name);
		if (control === undefined) {
			continue;
		}
		if (info.kind === "boolean") {
			control.input.checked = info.default !== 0;
		} else {
			if (control.auto !== null) {
				control.auto.checked = true;
			}
			control.input.value = info.default ?? Math.round((info.minimum + info.maximum) / 2);
			showValue(info);
		}
	}
}

function buildSettings() {
	const box = $("settings");
	for (const info of catalog) {
		if (info.kind === "voice") {
			continue;
		}
		const id = `setting-${info.name}`;
		const label = document.createElement("label");
		label.htmlFor = id;
		label.textContent = info.name;
		const input = document.createElement("input");
		input.id = id;
		const hint = document.createElement("small");
		hint.id = `${id}-hint`;
		hint.textContent = info.description;
		input.setAttribute("aria-describedby", hint.id);
		const output = document.createElement("output");
		output.htmlFor = id;
		let auto = null;
		if (info.kind === "boolean") {
			input.type = "checkbox";
		} else {
			input.type = "range";
			input.min = info.minimum;
			input.max = info.maximum;
			input.addEventListener("input", () => showValue(info));
			if (info.default === null) {
				auto = document.createElement("input");
				auto.type = "checkbox";
				auto.setAttribute("aria-label", `${info.name} from the voice`);
				auto.addEventListener("change", () => showValue(info));
				const autoLabel = document.createElement("label");
				autoLabel.append(auto, " auto");
				box.append(label, input, autoLabel, output, hint);
				controls.set(info.name, { input, output, auto });
				continue;
			}
		}
		box.append(label, input, output, hint);
		controls.set(info.name, { input, output, auto });
	}
	restoreDefaults();
}

async function startAudio() {
	if (context === null) {
		context = new AudioContext({ sampleRate: SAMPLE_RATE, latencyHint: "interactive" });
		await context.audioWorklet.addModule("player.js");
		player = new AudioWorkletNode(context, "spm-player", { numberOfInputs: 0, outputChannelCount: [1] });
		player.connect(context.destination);
		const channel = new MessageChannel();
		player.port.postMessage({ type: "worker", port: channel.port1 }, [channel.port1]);
		worker.postMessage({ type: "player", port: channel.port2 }, [channel.port2]);
		player.port.onmessage = ({ data }) => fromPlayer(data);
	}
	await context.resume();
}

function request(type) {
	return { type, id: ++nextId, text: $("text").value, ssml: $("ssml").checked, settings: settings() };
}

function fromPlayer(message) {
	if (message.id !== speaking) {
		return;
	}
	if (message.type === "started") {
		firstSound = performance.now() - startedAt;
	} else if (message.type === "mark") {
		$("marks").textContent = `Mark: ${message.name}`;
	} else if (message.type === "done") {
		speaking = null;
		$("stop").disabled = true;
		if (message.outcome === "completed") {
			status(`Done: ${(message.played / SAMPLE_RATE).toFixed(1)} s of speech, the first sound after ${Math.round(firstSound)} ms.`);
		} else if (message.outcome === "stopped") {
			status("Stopped.");
		}
	}
}

function wave(samples) {
	const header = new DataView(new ArrayBuffer(44));
	const text = (at, value) => [...value].forEach((c, i) => header.setUint8(at + i, c.charCodeAt(0)));
	text(0, "RIFF");
	header.setUint32(4, 36 + samples.byteLength, true);
	text(8, "WAVEfmt ");
	header.setUint32(16, 16, true);
	header.setUint16(20, 1, true);
	header.setUint16(22, 1, true);
	header.setUint32(24, SAMPLE_RATE, true);
	header.setUint32(28, SAMPLE_RATE * 2, true);
	header.setUint16(32, 2, true);
	header.setUint16(34, 16, true);
	text(36, "data");
	header.setUint32(40, samples.byteLength, true);
	return new Blob([header, samples], { type: "audio/wav" });
}

worker.onmessage = ({ data }) => {
	if (data.type === "ready") {
		catalog = data.settings;
		presets = data.presets;
		const voice = $("voice");
		for (const v of data.voices) {
			voice.add(new Option(`${v.name} (${v.id})`, v.index));
		}
		voice.value = catalog.find((i) => i.name === "voice").default;
		voice.addEventListener("change", () => catalog.forEach((info) => controls.has(info.name) && showValue(info)));
		buildSettings();
		for (const id of ["voice", "speak", "save"]) {
			$(id).disabled = false;
		}
		status(`Ready, version ${data.version}.`);
	} else if (data.type === "error") {
		if (data.id === speaking) {
			speaking = null;
			$("stop").disabled = true;
		}
		status(`Error: ${data.message}`);
	} else if (data.type === "rendered") {
		if (download !== null) {
			URL.revokeObjectURL(download);
		}
		download = URL.createObjectURL(wave(data.samples));
		const link = $("download");
		link.href = download;
		link.hidden = false;
		link.focus();
		status(`Rendered ${(data.samples.length / SAMPLE_RATE).toFixed(1)} s of speech.`);
	}
};

$("form").addEventListener("submit", async (event) => {
	event.preventDefault();
	await startAudio();
	const message = request("speak");
	speaking = message.id;
	startedAt = performance.now();
	firstSound = 0;
	$("marks").textContent = "";
	player.port.postMessage({ type: "play", id: message.id });
	worker.postMessage(message);
	$("stop").disabled = false;
	status("Speaking…");
});

function stop() {
	player?.port.postMessage({ type: "stop" });
	worker.postMessage({ type: "stop" });
	speaking = null;
	$("stop").disabled = true;
}

$("stop").addEventListener("click", () => {
	stop();
	status("Stopped.");
});

$("save").addEventListener("click", () => {
	stop();
	worker.postMessage(request("render"));
	status("Rendering…");
});

$("ssml").addEventListener("change", () => {
	const text = $("text");
	if ($("ssml").checked && !text.value.trimStart().startsWith("<")) {
		text.value = SSML_EXAMPLE;
	}
});

$("defaults").addEventListener("click", restoreDefaults);
