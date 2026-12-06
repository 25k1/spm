const REPORT_EVERY = 2048;

class Player extends AudioWorkletProcessor {
	constructor() {
		super();
		this.worker = null;
		this.reset(null);
		this.port.onmessage = ({ data }) => {
			if (data.type === "worker") {
				this.worker = data.port;
				this.worker.onmessage = ({ data }) => this.receive(data);
			} else {
				this.receive(data);
			}
		};
	}

	reset(id) {
		this.id = id;
		this.queue = [];
		this.offset = 0;
		this.played = 0;
		this.reported = 0;
		this.marks = [];
		this.end = null;
	}

	receive(message) {
		if (message.type === "play" || message.type === "stop") {
			this.reset(message.type === "play" ? message.id : null);
			return;
		}
		if (message.id !== this.id) {
			return;
		}
		if (message.type === "audio") {
			this.queue.push(message.samples);
		} else if (message.type === "mark") {
			this.marks.push(message);
		} else if (message.type === "end") {
			this.end = message;
		}
	}

	process(inputs, outputs) {
		const out = outputs[0][0];
		const started = this.played;
		let at = 0;
		while (at < out.length && this.queue.length > 0) {
			const chunk = this.queue[0];
			const count = Math.min(out.length - at, chunk.length - this.offset);
			for (let i = 0; i < count; i++) {
				out[at + i] = chunk[this.offset + i] / 32768;
			}
			at += count;
			this.offset += count;
			this.played += count;
			if (this.offset === chunk.length) {
				this.queue.shift();
				this.offset = 0;
			}
		}
		out.fill(0, at);
		if (this.id === null) {
			return true;
		}
		if (started === 0 && this.played > 0) {
			this.port.postMessage({ type: "started", id: this.id });
		}
		while (this.marks.length > 0 && this.marks[0].sample <= this.played) {
			this.port.postMessage({ type: "mark", id: this.id, name: this.marks.shift().name });
		}
		if (this.played - this.reported >= REPORT_EVERY || (this.queue.length === 0 && this.played > this.reported)) {
			this.reported = this.played;
			this.worker?.postMessage({ type: "played", id: this.id, played: this.played });
		}
		if (this.end !== null && this.queue.length === 0) {
			this.port.postMessage({ type: "done", id: this.id, outcome: this.end.outcome, played: this.played });
			this.reset(null);
		}
		return true;
	}
}

registerProcessor("spm-player", Player);
