import os
import sys
import tempfile
import threading
import unittest

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
MODULE = os.environ.get("SPM_MODULE", "")
LIBRARY = os.environ.get("SPM_LIBRARY", "")
PACK = os.environ.get("SPM_TEST_PACK", "")


def setUpModule():
	global spm
	if MODULE:
		sys.path.insert(0, MODULE)
	try:
		import spm
	except ImportError:
		raise unittest.SkipTest("no spm module") from None
	global LAST
	LAST = spm.voices()[-1]


class SettingsTest(unittest.TestCase):
	def test_catalog_matches_defaults(self):
		settings = spm.Settings()
		names = [info.name for info in spm.setting_infos()]
		self.assertEqual(len(names), len(set(names)))
		self.assertEqual(list(settings), names)
		self.assertEqual(len(settings), len(names))
		for info in spm.setting_infos():
			self.assertIsInstance(info.kind, spm.SettingKind)
			self.assertLessEqual(info.minimum, info.maximum)
			self.assertEqual(settings[info.name], info.default)

	def test_set_reset_and_reject(self):
		settings = spm.Settings(speed=4, stress=False, voice=LAST.id)
		self.assertEqual(settings["speed"], 4)
		self.assertEqual(settings["stress"], 0)
		self.assertEqual(settings["voice"], LAST.index)
		settings["voice"] = "Мышь"
		self.assertEqual(settings["voice"], 4)
		for name, value in [("speed", 15), ("pitch", 1), ("voice", "nobody"), ("speed", "fast"), ("speed", 2**40), ("volume", 1.5)]:
			with self.subTest(name=name, value=value), self.assertRaises(spm.SettingError):
				settings[name] = value
		self.assertEqual(settings["speed"], 4)
		copy = settings.copy()
		del settings["speed"]
		self.assertIsNone(settings["speed"])
		self.assertEqual(copy["speed"], 4)
		self.assertNotEqual(copy, settings)
		self.assertEqual(copy, copy.copy())
		self.assertIn("speed", settings)
		self.assertNotIn("pitch", settings)
		self.assertEqual(settings.update(speed=2)["speed"], 2)
		self.assertEqual(settings.as_dict()["voice"], 4)
		self.assertIn("voice=4", repr(settings))

	def test_voices_and_version(self):
		voices = spm.voices()
		self.assertEqual([v.index for v in voices], list(range(len(voices))))
		self.assertEqual((voices[9].index, voices[9].id, voices[9].name), (9, "captain", "Капитан"))
		if len(voices) == 11:
			self.assertEqual((voices[10].index, voices[10].id, voices[10].name), (10, "dictor", "Диктор"))
		else:
			self.assertEqual(len(voices), 10)
		self.assertRegex(spm.__version__, r"^\d+\.\d+\.\d+$")
		self.assertEqual(spm.SAMPLE_RATE, 22050)
		self.assertEqual((int(spm.LogLevel.WARNING), spm.LogLevel.WARNING.name), (2, "WARNING"))
		self.assertEqual((int(spm.SettingKind.VOICE), spm.SettingKind.VOICE.name), (2, "VOICE"))
		self.assertEqual(spm.SettingKind.VOICE, 2)

	def test_errors_carry_the_engine_message(self):
		self.assertTrue(issubclass(spm.SettingError, spm.Error))
		self.assertTrue(issubclass(spm.SettingError, ValueError))
		with self.assertRaisesRegex(spm.SettingError, "^unknown setting pitch$"):
			spm.Settings()["pitch"]
		with self.assertRaisesRegex(spm.SettingError, "^a break of 60001 ms is outside 0..60000$"):
			spm.Utterance().pause(60001)
		with self.assertRaisesRegex(spm.SettingError, "^an adjustment of speed by 101% is outside -100..100$"):
			spm.Utterance().adjust("speed", 101)
		with self.assertRaisesRegex(spm.SettingError, "^setting voice is not a number"):
			spm.Utterance().adjust("voice", 10)
		with self.assertRaisesRegex(spm.Error, "^<speak> is not closed$"):
			spm.Utterance.from_ssml("<speak>a")
		with self.assertRaisesRegex(spm.Error, "^line 1: expected word=replacement$"):
			spm.Dictionary.parse("без знака")

	def test_utterances_and_dictionaries_stand_alone(self):
		utterance = spm.Utterance("Раз.").mark("m").pause(100).set("voice", LAST.id).reset("voice").push().adjust("speed", 50).pop().spell("abc")
		self.assertEqual(len(utterance), 9)
		dictionary = spm.Dictionary.parse("кот=кошка\nre:(\\d+) руб=$1 рублей")
		self.assertEqual(len(dictionary), 2)
		self.assertEqual(dictionary.apply("Кот стоит 5 руб"), "кошка стоит 5 рублей")


class EngineTest(unittest.TestCase):
	@classmethod
	def setUpClass(cls):
		cls.engine = spm.Engine()

	def test_render_and_settings(self):
		default = self.engine.render("Проверка связи.")
		self.assertGreater(len(default), 0)
		self.assertEqual(len(default) % 2, 0)
		quiet = self.engine.render("Проверка связи.", volume=10)
		self.assertEqual(len(quiet), len(default))
		self.assertEqual(self.engine.render("Проверка связи.", self.engine.settings()), default)

	@unittest.skipUnless(os.path.isfile(PACK), "no resource pack")
	def test_a_pack_file_gives_the_same_voices_as_the_built_in_one(self):
		engine = spm.Engine(PACK)
		self.assertEqual(engine.render("Проверка связи.", fresh=True), spm.Engine().render("Проверка связи.", fresh=True))
		with self.assertRaises(spm.Error):
			spm.Engine("/nonexistent/speakingmouse.spmres")

	def test_stop_from_callback(self):
		calls = []
		completed = self.engine.speak("Раз два три четыре пять шесть семь восемь.", None, lambda data: calls.append(data) and False)
		self.assertFalse(completed)
		self.assertEqual(len(calls), 1)

	def test_stop_request_during_speech(self):
		engine = spm.Engine()
		calls = []

		def audio(data):
			calls.append(data)
			engine.stop()
			return True

		self.assertFalse(engine.speak("Раз два три четыре пять. Вышел зайчик погулять.", None, audio))
		self.assertEqual(len(calls), 1)
		self.assertTrue(engine.speak("Раз."))

	def test_callback_errors_propagate(self):
		def fail(data):
			raise RuntimeError("boom")

		with self.assertRaisesRegex(RuntimeError, "boom"):
			self.engine.speak("Проверка.", None, fail)

		def mark(name, sample):
			raise KeyError(name)

		with self.assertRaises(KeyError):
			self.engine.speak(self.engine.utterance().mark("x").text("Раз."), None, None, mark)

	def test_a_callback_cannot_reenter_the_engine(self):
		def audio(data):
			self.engine.render("Раз.")
			return True

		with self.assertRaisesRegex(spm.Error, "busy"):
			self.engine.speak("Проверка.", None, audio)

	def test_stress_and_preset(self):
		self.assertEqual(self.engine.stress("молоко"), "молоко'")
		preset = self.engine.preset(LAST.id)
		self.assertIsNone(preset.melody)
		self.assertTrue(0 <= preset.speed <= 9)
		self.assertEqual(self.engine.preset(LAST.index), preset)
		with self.assertRaises(spm.SettingError):
			self.engine.preset("nobody")

	def test_utterance_marks_and_breaks(self):
		marks = []
		audio = bytearray()
		utterance = self.engine.utterance().mark("start").text("Раз.").pause(100).set("voice", LAST.id).text("Два.").mark("end")
		self.assertTrue(self.engine.speak(utterance, None, lambda data: audio.extend(data) is None, lambda name, sample: marks.append((name, sample, len(audio) // 2))))
		self.assertEqual([m[0] for m in marks], ["start", "end"])
		for name, sample, delivered in marks:
			self.assertEqual(sample, delivered)
		with self.assertRaisesRegex(spm.Error, "trim"):
			self.engine.speak(self.engine.utterance("Раз.").set("trim", 0))

	def test_log(self):
		messages = []
		spm.set_log(lambda level, message: messages.append((level, message)), spm.LogLevel.DEBUG)
		try:
			self.engine.render("Раз.")
			self.assertIn((spm.LogLevel.DEBUG, "utterance of 1 items"), messages)
			with self.assertRaises(spm.Error):
				self.engine.speak(self.engine.utterance("Раз.").set("trim", 0))
			self.assertEqual(messages[-1][0], spm.LogLevel.WARNING)
			self.assertIn("trim", messages[-1][1])
			spm.set_log(lambda level, message: messages.append((level, message)), spm.LogLevel.ERROR)
			count = len(messages)
			self.engine.render("Раз.")
			self.assertEqual(len(messages), count)
		finally:
			spm.set_log(None)
		messages.clear()
		self.engine.render("Раз.")
		self.assertEqual(messages, [])

	def test_reset_state(self):
		first, second = "Мама мыла раму, а папа читал газету.", "Проверка связи."
		self.engine.reset_state()
		alone = self.engine.render(second)
		self.engine.render(first)
		self.engine.reset_state()
		self.assertEqual(self.engine.render(second), alone)
		self.engine.render(first)
		self.assertEqual(self.engine.render(second, fresh=True), alone)

	def test_dictionary(self):
		dictionary = spm.Dictionary.parse("пока=привет\nre:x=y")
		self.engine.reset_state()
		expected = self.engine.render("Привет.", fresh=True)
		self.engine.add_dictionary(dictionary)
		try:
			self.assertEqual(self.engine.render("Пока.", fresh=True), expected)
		finally:
			self.engine.clear_dictionaries()
		self.assertNotEqual(self.engine.render("Пока.", fresh=True), expected)
		with tempfile.TemporaryDirectory() as folder:
			path = os.path.join(folder, "my.dic")
			with open(path, "w", encoding="utf-8") as f:
				f.write("пока=привет\n")
			self.assertEqual(len(spm.Dictionary.load(path)), 1)
			self.engine.add_dictionary(path)
			try:
				self.assertEqual(self.engine.render("Пока.", fresh=True), expected)
			finally:
				self.engine.clear_dictionaries()
		with self.assertRaises(spm.Error):
			spm.Dictionary.load(os.path.join(ROOT, "missing.dic"))

	def test_ssml(self):
		self.engine.reset_state()
		plain = self.engine.render(self.engine.utterance("Раз.").mark("m").text(" Два."), fresh=True)
		marked = self.engine.ssml('<speak>Раз.<prosody rate="x-fast" volume="+50%"><mark name="m"/></prosody> Два.</speak>')
		self.assertEqual(self.engine.render(marked, fresh=True), plain)
		self.assertGreater(len(self.engine.render(self.engine.utterance().push().adjust("speed", 50).text("Раз.").pop())), 0)
		self.assertGreater(len(self.engine.render(self.engine.utterance().spell("abc"))), 0)

	def test_stream_matches_speak(self):
		utterance = self.engine.ssml('<speak>Раз <mark name="m"/>два. <break time="200ms"/>Три.</speak>')
		settings = self.engine.settings(voice=LAST.id)
		audio = bytearray()
		marks = []
		self.engine.reset_state()
		self.assertTrue(self.engine.speak(utterance, settings, lambda data: audio.extend(data) is None, lambda name, sample: marks.append(spm.Mark(name, sample))))
		self.engine.reset_state()
		streamed = bytearray()
		streamed_marks = []
		with self.engine.stream(utterance, settings) as stream:
			with self.assertRaisesRegex(spm.Error, "streaming"):
				self.engine.render("Раз.")
			self.assertIsNone(stream.completed)
			self.assertEqual(self.engine.preset(LAST.id), self.engine.preset(LAST.index))
			for event in stream:
				if isinstance(event, spm.Mark):
					streamed_marks.append(event)
				else:
					streamed.extend(event)
			self.assertTrue(stream.completed)
		self.assertEqual(streamed, audio)
		self.assertEqual(streamed_marks, marks)
		self.assertEqual(len(marks), 1)
		self.assertGreater(len(self.engine.render("Раз.")), 0)

	def test_an_abandoned_stream_gives_the_engine_back(self):
		stream = self.engine.stream(" ".join(["Раз два три четыре пять."] * 30))
		next(stream)
		del stream
		self.assertGreater(len(self.engine.render("Раз.")), 0)
		with self.assertRaisesRegex(spm.Error, "pop without a matching push"):
			self.engine.stream(self.engine.utterance().pop())
		self.assertGreater(len(self.engine.render("Раз.")), 0)

	def test_stop_from_another_thread_ends_a_stream(self):
		engine = spm.Engine()
		stream = engine.stream(" ".join(["Раз два три четыре пять. Вышел зайчик погулять."] * 30))
		next(stream)
		worker = threading.Thread(target=engine.stop)
		worker.start()
		worker.join()
		self.assertEqual(list(stream), [])
		self.assertFalse(stream.completed)
		self.assertGreater(len(engine.render("Раз.")), 0)

	def test_closed_engine(self):
		engine = spm.Engine()
		with engine.stream("Раз два три.") as stream:
			next(stream)
			engine.close()
			self.assertEqual(list(stream), [])
			self.assertFalse(stream.completed)
		with self.assertRaisesRegex(spm.Error, "closed"):
			engine.render("Раз.")
		engine.stop()
		engine.close()
		with spm.Engine() as other:
			self.assertGreater(len(other.render("Раз.")), 0)
		with self.assertRaisesRegex(spm.Error, "closed"):
			other.stress("мама")

	def test_engines_speak_in_parallel_threads(self):
		texts = ["Мама мыла раму.", "Проверка связи.", "Раз два три.", "Вышел зайчик погулять."]
		expected = [spm.Engine().render(text) for text in texts]
		results = [None] * len(texts)

		def work(i):
			results[i] = spm.Engine().render(texts[i])

		threads = [threading.Thread(target=work, args=(i,)) for i in range(len(texts))]
		for thread in threads:
			thread.start()
		for thread in threads:
			thread.join()
		self.assertEqual(results, expected)


@unittest.skipUnless(os.path.isfile(LIBRARY) and os.path.isfile(PACK), "no spmvoice library")
class SameAsCtypesTest(unittest.TestCase):
	def test_both_packages_give_the_same_audio(self):
		sys.path.insert(0, os.path.join(ROOT, "python"))
		import spm_ctypes

		native = spm.Engine(PACK)
		over_c = spm_ctypes.Engine(PACK, spm_ctypes.Library.load(LIBRARY))
		for voice in ["petrovich", "mouse", LAST.id]:
			for text in ["Мама мыла раму.", "В 1998 году было 25 человек.", "Открой NVDA, а потом скажи hello world."]:
				with self.subTest(voice=voice, text=text):
					self.assertEqual(native.render(text, voice=voice, rate=70), over_c.render(text, voice=voice, rate=70))


if __name__ == "__main__":
	unittest.main()
