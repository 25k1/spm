import argparse
import os
import sys
import time
import wave

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "python"))

import spm_ctypes as spm

TEXT = ('Здравствуйте! Это говорящая мышь, версия пять ноль. Сегодня хорошая погода, и мы снова разговариваем. '
        'Ты придёшь завтра? Нет! Да, конечно... В 1998 году было 25 человек. '
        'Открой Microsoft Word и NVDA, а потом скажи hello world.')


def write_wav(path, pcm):
	with wave.open(path, "wb") as f:
		f.setnchannels(1)
		f.setsampwidth(2)
		f.setframerate(spm.SAMPLE_RATE)
		f.writeframes(pcm)


def parse_variant(text):
	label, _, assignments = text.partition(":")
	settings = {}
	for item in filter(None, assignments.split(",")):
		key, _, value = item.partition("=")
		settings[key.strip()] = int(value)
	return label, settings


def main():
	ap = argparse.ArgumentParser(description="Render every voice into waves/<label> for listening comparisons")
	ap.add_argument("label")
	ap.add_argument("--text", default=TEXT)
	ap.add_argument("--ssml", action="store_true", help="read the text as SSML")
	ap.add_argument("--voices", help="comma-separated voice ids; all voices by default")
	ap.add_argument("--variant", action="append", default=[], help="label:setting=value,... rendered as an extra file per voice")
	ap.add_argument("--library", default=os.path.join(ROOT, "target", "release", spm.LIBRARY_NAME))
	ap.add_argument("--resources", default=os.path.join(ROOT, "data", "speakingmouse.spmres"))
	ap.add_argument("--out", default=os.path.join(ROOT, "waves"))
	a = ap.parse_args()
	folder = os.path.join(a.out, a.label)
	os.makedirs(folder, exist_ok=True)
	log = []
	library = spm.Library.load(a.library)
	chosen = set(a.voices.split(",")) if a.voices else None
	variants = [parse_variant(v) for v in a.variant] or [("", {})]
	for voice in spm.voices(library):
		if chosen is not None and voice.id not in chosen:
			continue
		for label, settings in variants:
			started = time.time()
			with spm.Engine(a.resources, library) as engine:
				speech = engine.ssml(a.text) if a.ssml else a.text
				pcm = engine.render(speech, voice=voice.index, **settings)
			suffix = "-" + label if label else ""
			write_wav(os.path.join(folder, "%02d-%s%s.wav" % (voice.index + 1, voice.name.lower(), suffix)), pcm)
			described = ", ".join("%s=%d" % item for item in settings.items()) or "defaults"
			log.append("%s %s (%s): %.2f s audio, %.2f s to render" % (voice.name, label or "-", described, len(pcm) / 2 / spm.SAMPLE_RATE, time.time() - started))
			print(log[-1], flush=True)
	with open(os.path.join(folder, "info.txt"), "a", encoding="utf-8") as f:
		f.write("label: %s\ndate: %s\ntext: %s\n\n%s\n\n" % (a.label, time.strftime("%Y-%m-%d %H:%M"), a.text, "\n".join(log)))


if __name__ == "__main__":
	main()
